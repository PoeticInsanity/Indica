#!/usr/bin/env python3
"""Indica 0.2.0 local test-report helper (not shipped in releases).

Reads launcher.log and optionally an indica-frames-*.csv captured with the
Test diagnostics toggle. Pass --log explicitly.

Session rules:
  - Sessions are split on Play markers and end at their own `Play finished`
    boundary (or the next launcher operation marker).
  - The latest Play is selected by default. If it has no measurements the
    report returns insufficient data instead of borrowing an older run.
    Use --session N (1-based Play number) to inspect a historical run.
  - build_id, upstream_version and indica_version are kept with the session.
  - Per-window FPS is frames * 1,000,000 / total_interval_us. Window-level
    startup detection (draws >= 1500) separates startup, the first high-draw
    world-entry window, and steady gameplay windows.

CSV rules:
  - Leading/trailing startup rows before the first and after the last row
    with draws >= 1500 are skipped. Every interval between those boundaries is
    kept, including zero-draw frames inside active gameplay; their count is
    reported separately.
  - Explicit --csv must exist. Automatic CSV selection binds the CSV filename
    timestamp to the selected session start (within 120 s) and requires diag=on.

A/B flags explicitly separate the existing 29.5 fps window tolerance from the
strict 30 fps average, require valid steady segments on both sides, and compare
CSV hitch counts as per-minute rates over matching-duration runs.
"""
from __future__ import annotations
import argparse
import csv
import json
import re
import statistics
import sys
from datetime import datetime, timezone
from pathlib import Path

MIN_DRAWS = 1500
MIN_COMPARE_SECONDS = 60.0
CSV_MATCH_SECONDS = 120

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
RE_TS = re.compile(r'20\d\d-\d\d-\d\dT(\d\d):(\d\d):(\d\d)(?:\.\d+)?Z')
RE_CSV_STAMP = re.compile(r'indica-frames-(\d+)\.csv$')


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


def session_start_epoch(lines: list[str]) -> float | None:
    """First UTC timestamp in the session, converted to a Unix timestamp."""
    for line in lines:
        m = RE_TS.search(line)
        if m:
            hh, mm, ss = (int(x) for x in m.groups())
            # Only the time is in the line; take the date from the ISO prefix.
            dm = re.search(r'(20\d\d)-(\d\d)-(\d\d)T', line)
            if not dm:
                continue
            try:
                return datetime(int(dm.group(1)), int(dm.group(2)), int(dm.group(3)), hh, mm, ss,
                                tzinfo=timezone.utc).timestamp()
            except ValueError:
                continue
    return None


def find_csv(log: Path, explicit: str | None, session_epoch: float | None, allow_auto: bool) -> Path | None:
    if explicit:
        p = Path(explicit)
        if not p.exists():
            raise FileNotFoundError(f"CSV not found: {p}")
        return p
    if not allow_auto or session_epoch is None:
        return None
    folders = []
    for folder in [log.parent / "logs", log.parent, log.parent.parent / "logs"]:
        if folder not in folders:
            folders.append(folder)
    candidates: list[tuple[float, Path]] = []
    for folder in folders:
        try:
            for candidate in folder.glob("indica-frames-*.csv"):
                m = RE_CSV_STAMP.search(candidate.name)
                if not m:
                    continue
                delta = abs(float(m.group(1)) - session_epoch)
                if delta <= CSV_MATCH_SECONDS:
                    candidates.append((delta, candidate))
        except OSError:
            continue
    if not candidates:
        return None
    candidates.sort(key=lambda item: (item[0], -item[1].stat().st_mtime))
    return candidates[0][1]


def summarize_windows(windows: list[dict]) -> dict:
    if not windows:
        return {"windows": 0}
    fps = [w["fps"] for w in windows]
    p99 = [w["p99_ms"] for w in windows]
    longest = [w["longest_ms"] for w in windows]
    draws = [w["draws"] for w in windows if w.get("draws") is not None]
    total_frames = sum(w["frames"] for w in windows)
    total_seconds = sum(w["duration_s"] for w in windows)
    weighted_fps = (total_frames / total_seconds) if total_seconds > 0 else 0.0
    return {
        "windows": len(windows),
        "frames": total_frames,
        "seconds": round(total_seconds, 3),
        "fps_mean": round(weighted_fps, 4),
        "fps_mean_unweighted_windows": round(statistics.mean(fps), 4),
        "fps_min": round(min(fps), 3),
        "fps_max": round(max(fps), 3),
        "windows_below_29_5": sum(1 for x in fps if x < 29.5),
        "windows_below_30_strict": sum(1 for x in fps if x < 30.0),
        "p99_median": round(statistics.median(p99), 3),
        "p99_max": max(p99),
        "longest_max": max(longest),
        "windows_longest_ge50": sum(1 for x in longest if x >= 50.0),
        "windows_longest_ge65": sum(1 for x in longest if x >= 65.0),
        "windows_longest_ge100": sum(1 for x in longest if x >= 100.0),
        "draws_mean": round(statistics.mean(draws)) if draws else None,
        "draws_max": round(max(draws)) if draws else None,
    }


def parse_session(lines: list[str], source: Path, total_log_lines: int, line_offset: int, play_number: int) -> dict:
    session = {
        "play_number": play_number, "lines": len(lines), "log": str(source),
        "session_start_line": line_offset + 1, "build_id": None,
        "upstream_version": None, "indica_version": None,
        "header": {}, "windows": [], "hitch_warnings": [], "diag": None, "memory": [],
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
            session["upstream_version"], session["indica_version"], session["build_id"] = m.group(1), m.group(2), m.group(3)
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
            frames, total_us = int(m.group(1)), int(m.group(7))
            duration_s = total_us / 1_000_000.0
            reported = draws = preparing = gpu = None
            for j in range(i + 1, min(len(lines), i + 13)):
                nxt = lines[j]
                if RE_PRESENT.search(nxt):
                    break
                fm = RE_FPS_INFO.search(nxt)
                if fm:
                    reported, draws = float(fm.group(1)), float(fm.group(3))
                    pm, gm = RE_PREP.search(nxt), RE_GPU.search(nxt)
                    preparing = float(pm.group(1)) if pm else None
                    gpu = float(gm.group(1)) if gm else None
                    break
            fps = (frames * 1_000_000.0 / total_us) if total_us > 0 else (reported or 0.0)
            windows.append({
                "line": line_offset + i + 1, "frames": frames, "total_interval_us": total_us,
                "duration_s": duration_s, "fps": fps, "reported_fps": reported, "draws": draws,
                "shortest_ms": float(m.group(2)), "median_ms": float(m.group(3)),
                "p95_ms": float(m.group(4)), "p99_ms": float(m.group(5)),
                "longest_ms": float(m.group(6)), "preparing_ms": preparing, "gpu_ms": gpu,
            })
        i += 1
    gameplay = [w for w in windows if w.get("draws") is not None and w["draws"] >= MIN_DRAWS]
    startup = [w for w in windows if w.get("draws") is None or w["draws"] < MIN_DRAWS]
    world_entry = gameplay[0] if gameplay else None
    steady = gameplay[1:] if len(gameplay) > 1 else []
    warn = session["hitch_warnings"]
    session["windows"] = windows
    session["session_start_epoch"] = session_start_epoch(lines)
    session["startup"] = summarize_windows(startup)
    session["world_entry"] = world_entry
    session["steady"] = summarize_windows(steady)
    session["gameplay"] = summarize_windows(gameplay)
    session["hitch_counts"] = {
        "runtime_warnings": len(warn),
        "warning_max_ms": max((h["dt_ms"] for h in warn), default=None),
        "warning_ge100": sum(1 for h in warn if h["dt_ms"] >= 100.0),
        "warning_ge200": sum(1 for h in warn if h["dt_ms"] >= 200.0),
        "warning_threshold_note": "runtime warning lines use the runtime threshold (default 65 ms); use CSV intervals for exact 50 ms counts",
    }
    session["insufficient_data"] = len(gameplay) == 0
    session["steady_insufficient"] = len(steady) == 0
    session["total_log_lines"] = total_log_lines
    return session


def parse_log(path: Path, session_number: int | None = None) -> dict:
    raw = path.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n")
    lines = raw.splitlines()
    starts = [i for i, line in enumerate(lines) if line.startswith("[launcher] Play ")
              and not line.startswith("[launcher] Play finished")]
    sessions: list[tuple[int, int, list[str]]] = []
    if starts:
        for k, start in enumerate(starts):
            next_start = starts[k + 1] if k + 1 < len(starts) else len(lines)
            end = next_start
            for j in range(start + 1, next_start):
                if lines[j].startswith("[launcher] Play finished"):
                    end = j + 1
                    break
            sessions.append((start + 1, end, lines[start:end]))
    else:
        sessions = [(1, len(lines), lines)]
    if not sessions:
        return {"log": str(path), "play_number": 0, "windows": [], "insufficient_data": True}
    if session_number is not None:
        if session_number < 1 or session_number > len(sessions):
            raise ValueError(f"--session {session_number} out of range (1..{len(sessions)})")
        chosen = sessions[session_number - 1]
    else:
        chosen = sessions[-1]  # latest Play only; never borrow an older run
    start, _end, seg = chosen
    data = parse_session(seg, path, len(lines), start - 1, len(sessions) if session_number is None else session_number)
    data["play_session_line"] = start
    data["play_sessions_in_log"] = len(sessions)
    data["selected_session"] = session_number or len(sessions)
    return data


def parse_csv(path: Path) -> dict:
    rows: list[tuple[float, float, float]] = []
    skipped_header_or_bad = 0
    with path.open(newline="", encoding="utf-8", errors="replace") as f:
        for row in csv.DictReader(f):
            try:
                rows.append((float(row["interval_ms"]), float(row["draws"]), float(row.get("time_ms", 0) or 0)))
            except (KeyError, TypeError, ValueError):
                skipped_header_or_bad += 1
    if not rows:
        return {"csv": str(path), "frames": 0, "insufficient_data": True, "skipped_bad_rows": skipped_header_or_bad}
    active = [i for i, (_, draws, _) in enumerate(rows) if draws >= MIN_DRAWS]
    if not active:
        return {"csv": str(path), "frames": 0, "insufficient_data": True,
                "leading_menu_rows": len(rows), "skipped_bad_rows": skipped_header_or_bad}
    first, last = active[0], active[-1]
    kept = rows[first:last + 1]
    if len(kept) < 2:
        return {"csv": str(path), "frames": len(kept), "insufficient_data": True,
                "leading_menu_rows": first, "trailing_menu_rows": len(rows) - last - 1}
    intervals = [r[0] for r in kept]
    draws = [r[1] for r in kept]
    ordered = sorted(intervals)

    def pct(q: float) -> float:
        return ordered[min(len(ordered) - 1, max(0, round((len(ordered) - 1) * q)))]

    def low(tail: float) -> float:
        ms = pct(1.0 - tail)
        return 1000.0 / ms if ms > 0 else 0.0

    def rate(count: int, seconds: float) -> float:
        return round(count * 60.0 / seconds, 3) if seconds > 0 else 0.0

    seconds = sum(intervals) / 1000.0
    zero_draw = sum(1 for d in draws if d == 0)
    low_draw = sum(1 for d in draws if d < MIN_DRAWS)
    ge50 = sum(1 for x in ordered if x >= 50.0)
    ge65 = sum(1 for x in ordered if x >= 65.0)
    ge100 = sum(1 for x in ordered if x >= 100.0)
    mean_ms = statistics.mean(intervals)
    return {
        "csv": str(path), "frames": len(ordered), "seconds": round(seconds, 2),
        "skipped_leading_menu_rows": first, "skipped_trailing_menu_rows": len(rows) - last - 1,
        "zero_draw_intervals": zero_draw, "low_draw_intervals_inside_gameplay": low_draw,
        "fps_mean": round(1000.0 / mean_ms, 4), "p50_ms": pct(0.5), "p95_ms": pct(0.95),
        "p99_ms": pct(0.99), "p99_9_ms": pct(0.999), "max_ms": max(ordered),
        "low1_fps": round(low(0.01), 3), "low0_1_fps": round(low(0.001), 3),
        "intervals_ge_34": sum(1 for x in ordered if x >= 34.0),
        "intervals_ge_50": ge50, "intervals_ge_65": ge65, "intervals_ge_100": ge100,
        "intervals_ge_50_per_min": rate(ge50, seconds),
        "intervals_ge_65_per_min": rate(ge65, seconds),
        "intervals_ge_100_per_min": rate(ge100, seconds),
        "draws_mean": round(statistics.mean(draws)), "draws_max": round(max(draws)),
    }


def side_view(s: dict) -> dict:
    return {
        "indica": s.get("indica_version") or s.get("indica"), "upstream": s.get("upstream_version"),
        "build_id": s.get("build_id"), "header": s.get("header") or {},
        "session_start_epoch": s.get("session_start_epoch"),
        "startup": s.get("startup") or {"windows": 0}, "world_entry": s.get("world_entry"),
        "steady": s.get("steady") or {"windows": 0}, "gameplay": s.get("gameplay") or {"windows": 0},
        "hitch_counts": s.get("hitch_counts") or {}, "diag": s.get("diag"),
        "csv_report": s.get("csv_report"), "csv_session_matched": s.get("csv_session_matched"),
    }


def compare(base: dict, cand: dict, min_seconds: float = MIN_COMPARE_SECONDS) -> dict:
    b, c = side_view(base), side_view(cand)
    bs, cs = b["steady"], c["steady"]
    bc, cc = b["csv_report"] or {}, c["csv_report"] or {}
    notes: list[str] = []
    ab_valid = (bs.get("windows", 0) > 0 and cs.get("windows", 0) > 0
                and bs.get("seconds", 0) >= min_seconds and cs.get("seconds", 0) >= min_seconds)
    if bs.get("windows", 0) == 0:
        notes.append("baseline has no steady gameplay windows")
    elif bs.get("seconds", 0) < min_seconds:
        notes.append(f"baseline steady segment shorter than {min_seconds:g}s")
    if cs.get("windows", 0) == 0:
        notes.append("candidate has no steady gameplay windows")
    elif cs.get("seconds", 0) < min_seconds:
        notes.append(f"candidate steady segment shorter than {min_seconds:g}s")
    if not cand.get("csv_report"):
        notes.append("candidate CSV not attached; CSV interval flags unavailable")
    if notes:
        ab_valid = False
    if b["header"] and c["header"]:
        for key in ("resolution", "rt", "dlssPreset", "secondaryMipBias", "cpuPlacement", "listPriority", "translatorThreads"):
            if b["header"].get(key) != c["header"].get(key):
                notes.append(f"header differs: {key} baseline={b['header'].get(key)} candidate={c['header'].get(key)}")
    flags = {
        "ab_valid": ab_valid,
        "insufficient_data": not ab_valid,
        "candidate_steady_floor_29_5_tolerance": bool(
            cs.get("windows", 0) > 0 and cs.get("fps_min", 0.0) >= 29.5 and cs.get("windows_below_29_5", 1) == 0),
        "candidate_steady_strict_30fps_average": bool(
            cs.get("windows", 0) > 0 and cs.get("windows_below_30_strict", 1) == 0),
        "candidate_steady_p99_max_ms": cs.get("p99_max"),
        "candidate_steady_longest_max_ms": cs.get("longest_max"),
    }
    if ab_valid:
        flags["baseline_steady_floor_29_5_tolerance"] = bool(
            bs.get("fps_min", 0.0) >= 29.5 and bs.get("windows_below_29_5", 1) == 0)
    if not cc.get("insufficient_data") and not bc.get("insufficient_data"):
        flags["csv_50ms_per_min_candidate"] = cc.get("intervals_ge_50_per_min")
        flags["csv_50ms_per_min_baseline"] = bc.get("intervals_ge_50_per_min")
        flags["csv_100ms_per_min_candidate"] = cc.get("intervals_ge_100_per_min")
        flags["csv_100ms_per_min_baseline"] = bc.get("intervals_ge_100_per_min")
        flags["csv_durations_match_within_25pct"] = (
            bc.get("seconds", 0) > 0 and
            abs(cc.get("seconds", 0) - bc.get("seconds", 0)) <= 0.25 * max(cc.get("seconds", 0), bc.get("seconds", 0)))
        flags["csv_50ms_rate_not_worse"] = (
            flags["csv_durations_match_within_25pct"]
            and cc.get("intervals_ge_50_per_min", 0) <= bc.get("intervals_ge_50_per_min", 0) + 1.0)
    flags["notes"] = notes
    return {"baseline": b, "candidate": c, "flags": flags}


def fmt_side(name: str, s: dict) -> list[str]:
    steady = s.get("steady") or {}
    out = []
    if steady.get("windows", 0) == 0:
        out.append(f"{name:9} indica={s.get('indica')} build_id={s.get('build_id')} steady=INSUFFICIENT_DATA")
    else:
        out.append(
            f"{name:9} indica={s.get('indica')} build_id={s.get('build_id')} steady windows={steady['windows']} "
            f"seconds={steady['seconds']} fps_mean={steady['fps_mean']} min={steady['fps_min']} "
            f"below29.5={steady['windows_below_29_5']} strict<30={steady['windows_below_30_strict']} "
            f"p99max={steady['p99_max']} longest={steady['longest_max']}")
    entry = s.get("world_entry")
    if entry:
        out.append(f"          world_entry(line {entry['line']}): fps={entry['fps']:.2f} longest={entry['longest_ms']} draws={entry['draws']}")
    csvr = s.get("csv_report")
    if csvr:
        if csvr.get("insufficient_data"):
            out.append(f"          csv=INSUFFICIENT_DATA ({csvr.get('csv')})")
        else:
            out.append(
                f"          csv frames={csvr['frames']} seconds={csvr['seconds']} zero_draw_kept={csvr['zero_draw_intervals']} "
                f"fps_mean={csvr['fps_mean']} low1={csvr['low1_fps']} ge50={csvr['intervals_ge_50']} "
                f"({csvr['intervals_ge_50_per_min']}/min) ge100={csvr['intervals_ge_100']} "
                f"({csvr['intervals_ge_100_per_min']}/min)")
    if s.get("header"):
        out.append(f"          header={json.dumps(s['header'], ensure_ascii=False)}")
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--log", required=True)
    ap.add_argument("--session", type=int, help="1-based Play session number; default is the latest Play")
    ap.add_argument("--csv", help="explicit indica-frames-*.csv path (must exist)")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--json-out")
    ap.add_argument("--baseline", help="baseline JSON produced by --json-out")
    ap.add_argument("--min-seconds", type=float, default=MIN_COMPARE_SECONDS)
    args = ap.parse_args()
    log = Path(args.log)
    if not log.exists():
        print(f"Log not found: {log}", file=sys.stderr)
        return 2
    try:
        data = parse_log(log, args.session)
    except ValueError as error:
        print(str(error), file=sys.stderr)
        return 2
    header = data.get("header") or {}
    try:
        csv_path = find_csv(log, args.csv, data.get("session_start_epoch"),
                            allow_auto=header.get("diag") != "off")
    except FileNotFoundError as error:
        print(str(error), file=sys.stderr)
        return 2
    data["csv_session_matched"] = bool(csv_path and (args.csv or header.get("diag") != "off"))
    if csv_path:
        data["csv_report"] = parse_csv(csv_path)
    if args.json_out:
        Path(args.json_out).write_text(json.dumps(data, indent=2), encoding="utf-8")
    if args.baseline:
        base = json.loads(Path(args.baseline).read_text(encoding="utf-8"))
        result = compare(base, data, args.min_seconds)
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
    print(f"selected_session={data.get('selected_session')}/{data.get('play_sessions_in_log')} "
          f"session_start_line={data.get('play_session_line')} "
          f"upstream={data.get('upstream_version')} indica={data.get('indica_version')} build_id={data.get('build_id')}")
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
