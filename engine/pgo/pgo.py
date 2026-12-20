# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks for the profile-guided build (see README.md beside this script).

  pgo.py gate LOG --profile P --report R [--max-missing N] [--max-mismatch N] [--enforce 0|1]
      Reads the JSON messages of a cargo build with -Cprofile-use, prints its other diagnostics, counts the
      functions built without profile data (missing) and those whose profile no longer matches their code
      (mismatched), writes the report and fails when a count is over its limit.
  pgo.py exports EXE NAME...      Fails unless EXE exports every NAME.
  pgo.py instrumented EXE         Exit 0 when EXE carries profile counters, 1 when it does not.
  pgo.py sizes EXE [--max-kb N] [--baseline EXE --max-growth-pct P] [--top N] [--symbolizer PATH]
      The code size of EXE from its unwind table: .text and the largest functions. Fails when a function is over
      N KiB, or when .text grew by more than P % against the baseline (the build before it).
  pgo.py coverage LLVM_PROFDATA PROFILE [SCENE=PROFILE ...]
      Functions in the profile, how many ran, and what each scene adds.
"""

import argparse
import hashlib
import json
import os
import re
import struct
import subprocess
import sys
from collections import Counter

MISSING = re.compile(r"no profile data available for function (\S+)")
MISMATCH = re.compile(r"(?:function control flow change detected \(hash mismatch\)|malformed instrumentation profile data) (\S+)")
COUNTER_SECTIONS = (".lprfc", ".lprfd", ".lprfn")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


class Pe:
    def __init__(self, path):
        with open(path, "rb") as f:
            self.data = f.read()
        d = self.data
        if d[:2] != b"MZ":
            raise ValueError(f"{path}: not a PE image")
        pe = struct.unpack_from("<I", d, 0x3C)[0]
        if d[pe:pe + 4] != b"PE\0\0":
            raise ValueError(f"{path}: no PE signature")
        sections, optional_size = struct.unpack_from("<H12xH", d, pe + 6)
        opt = pe + 24
        if struct.unpack_from("<H", d, opt)[0] != 0x20B:
            raise ValueError(f"{path}: not a 64-bit image")
        self.image_base = struct.unpack_from("<Q", d, opt + 24)[0]
        count = struct.unpack_from("<I", d, opt + 108)[0]
        self.dirs = [struct.unpack_from("<II", d, opt + 112 + 8 * i) for i in range(count)]
        self.sections = []
        table = opt + optional_size
        for i in range(sections):
            raw = d[table + 40 * i:table + 40 * i + 40]
            name = raw[:8].rstrip(b"\0").decode("ascii", "replace")
            vsize, va, rsize, roff = struct.unpack_from("<IIII", raw, 8)
            self.sections.append((name, va, vsize, roff, rsize))

    def offset(self, rva):
        for _, va, vsize, roff, rsize in self.sections:
            if va <= rva < va + max(vsize, rsize):
                return roff + rva - va
        raise ValueError(f"RVA {rva:#x} is in no section")

    def section(self, name):
        return next((s for s in self.sections if s[0] == name), None)

    def exports(self):
        rva, size = self.dirs[0] if self.dirs else (0, 0)
        if not rva:
            return []
        o = self.offset(rva)
        names, table = struct.unpack_from("<II", self.data, o + 24)[0], struct.unpack_from("<I", self.data, o + 32)[0]
        out = []
        for i in range(names):
            at = self.offset(struct.unpack_from("<I", self.data, self.offset(table) + 4 * i)[0])
            out.append(self.data[at:self.data.index(b"\0", at)].decode("ascii", "replace"))
        return out

    def functions(self):
        rva, size = self.dirs[3] if len(self.dirs) > 3 else (0, 0)
        if not rva:
            return []
        o = self.offset(rva)
        out = []
        for i in range(size // 12):
            begin, end, _ = struct.unpack_from("<III", self.data, o + 12 * i)
            if end > begin:
                out.append((begin, end - begin))
        return out


def cmd_exports(args):
    have = set(Pe(args.exe).exports())
    missing = [n for n in args.names if n not in have]
    for n in args.names:
        print(f"  export {n}: {'yes' if n not in missing else 'NO'}")
    return 1 if missing else 0


def cmd_instrumented(args):
    pe = Pe(args.exe)
    found = [n for n in COUNTER_SECTIONS if pe.section(n)]
    print(f"  profile counter sections in {os.path.basename(args.exe)}: {', '.join(found) if found else 'none'}")
    return 0 if found else 1


def symbolize(symbolizer, exe, rvas):
    if not symbolizer or not rvas:
        return {}
    try:
        text = subprocess.run(
            [symbolizer, "--obj=" + exe, "--relative-address", "--functions=linkage", "--no-inlines", "--demangle"],
            input="".join(f"{r:#x}\n" for r in rvas), capture_output=True, text=True, timeout=120).stdout
    except (OSError, subprocess.SubprocessError):
        return {}
    blocks = [b.splitlines() for b in text.strip().split("\n\n")]
    return {r: b[0] for r, b in zip(rvas, blocks) if b and b[0] != "??"}


def cmd_sizes(args):
    pe = Pe(args.exe)
    text = pe.section(".text")
    funcs = sorted(pe.functions(), key=lambda f: -f[1])
    largest = funcs[0][1] if funcs else 0
    print(f"  {os.path.basename(args.exe)}: {os.path.getsize(args.exe) / 1048576:.1f} MiB, .text "
          f"{(text[2] if text else 0) / 1048576:.2f} MiB, {len(funcs)} unwind entries, the largest {largest / 1024:.1f} KiB")
    growth = None
    if args.baseline and os.path.isfile(args.baseline):
        base = Pe(args.baseline)
        base_text = base.section(".text")
        base_largest = max((f[1] for f in base.functions()), default=0)
        if base_text and text:
            growth = (text[2] - base_text[2]) * 100 / base_text[2]
            print(f"  against the build before it: .text {base_text[2] / 1048576:.2f} MiB -> {text[2] / 1048576:.2f} MiB "
                  f"({growth:+.1f} %), the largest function {base_largest / 1024:.1f} KiB -> {largest / 1024:.1f} KiB")
    top = funcs[:args.top]
    names = symbolize(args.symbolizer, args.exe, [r for r, _ in top])
    for rva, size in top:
        print(f"    {size / 1024:8.1f} KiB  RVA {rva:#010x}  {names.get(rva, '')}")
    over = [f for f in funcs if f[1] > args.max_kb * 1024]
    failed = False
    if over:
        print(f"  size guard: {len(over)} function(s) over {args.max_kb} KiB (COROQ_PGO_MAX_FUNCTION_KB)")
        failed = True
    if growth is not None and growth > args.max_growth_pct:
        print(f"  size guard: .text grew by {growth:.1f} %, over {args.max_growth_pct} % (COROQ_PGO_MAX_TEXT_GROWTH_PCT)")
        failed = True
    if not failed:
        print(f"  size guard: passed (no function over {args.max_kb} KiB"
              + (f", .text growth under {args.max_growth_pct} %)" if growth is not None else ", no build before it to compare)"))
    return 1 if failed else 0


def package_name(package_id):
    if " " in package_id:
        return package_id.split(" ", 1)[0]
    url, _, fragment = package_id.partition("#")
    if "@" in fragment:
        return fragment.split("@", 1)[0]
    return url.rstrip("/").rsplit("/", 1)[-1] or "?"


def cmd_gate(args):
    missing, mismatched = Counter(), Counter()
    missing_names, mismatched_names = [], []
    errors, executables, other = 0, [], []
    with open(args.log, encoding="utf-8", errors="replace") as f:
        for line in f:
            if not line.startswith("{"):
                continue
            try:
                m = json.loads(line)
            except json.JSONDecodeError:
                continue
            if m.get("reason") == "compiler-artifact" and m.get("executable"):
                executables.append(m["executable"])
            if m.get("reason") != "compiler-message":
                continue
            msg = m.get("message") or {}
            text = msg.get("message") or ""
            package = package_name(m.get("package_id") or "?")
            if (found := MISSING.search(text)):
                missing[package] += 1
                missing_names.append(f"{package} {found.group(1)}")
            elif (found := MISMATCH.search(text)):
                mismatched[package] += 1
                mismatched_names.append(f"{package} {found.group(1)}")
            else:
                if msg.get("level") in ("error", "error: internal compiler error"):
                    errors += 1
                if msg.get("rendered") and not text.startswith("aborting due to"):
                    other.append(msg["rendered"])
    for rendered in other:
        sys.stderr.write(rendered)
    total_missing, total_mismatched = sum(missing.values()), sum(mismatched.values())
    over = total_missing > args.max_missing or total_mismatched > args.max_mismatch
    verdict = "refused" if over and args.enforce else ("over the limits (not enforced)" if over else "passed")
    lines = [
        f"profile: {args.profile}",
        f"profile sha256: {sha256(args.profile) if os.path.isfile(args.profile) else 'missing'}",
        f"functions without profile data (missing): {total_missing} (limit {args.max_missing})",
        f"functions whose profile no longer matches (mismatched): {total_mismatched} (limit {args.max_mismatch})",
        f"freshness gate: {verdict}",
    ]
    for exe in executables:
        if os.path.isfile(exe):
            lines.append(f"{os.path.basename(exe)} sha256: {sha256(exe)}")
    if missing or mismatched:
        lines.append("by crate (missing / mismatched):")
        for package in sorted(set(missing) | set(mismatched), key=lambda p: -(missing[p] + mismatched[p])):
            lines.append(f"  {package}: {missing[package]} / {mismatched[package]}")
    with open(args.report, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    with open(os.path.splitext(args.report)[0] + "-functions.txt", "w", encoding="utf-8", newline="\n") as f:
        f.write("".join(f"missing {n}\n" for n in missing_names) + "".join(f"mismatched {n}\n" for n in mismatched_names))
    print("\n".join("  " + l for l in lines))
    if errors:
        return 2
    return 1 if over and args.enforce else 0


def covered(profdata, profile):
    out = subprocess.run([profdata, "show", "--covered", profile], capture_output=True, text=True, check=True).stdout
    return {l.strip() for l in out.splitlines() if l.strip()}


def total(profdata, profile):
    out = subprocess.run([profdata, "show", profile], capture_output=True, text=True, check=True).stdout
    found = re.search(r"Total functions: (\d+)", out)
    return int(found.group(1)) if found else 0


def cmd_coverage(args):
    ran = covered(args.profdata, args.profile)
    print(f"  {os.path.basename(args.profile)}: {total(args.profdata, args.profile)} functions, {len(ran)} ran during the training")
    scenes = [s.split("=", 1) for s in args.scenes]
    sets = {name: covered(args.profdata, path) for name, path in scenes}
    for name, own in sets.items():
        others = set().union(*(s for n, s in sets.items() if n != name))
        print(f"    scene {name}: {len(own)} functions ran, {len(own - others)} of them in no other scene")
    return 0


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    g = sub.add_parser("gate")
    g.add_argument("log")
    g.add_argument("--profile", required=True)
    g.add_argument("--report", required=True)
    g.add_argument("--max-missing", type=int, default=499)
    g.add_argument("--max-mismatch", type=int, default=5)
    g.add_argument("--enforce", type=int, default=1)
    e = sub.add_parser("exports")
    e.add_argument("exe")
    e.add_argument("names", nargs="+")
    i = sub.add_parser("instrumented")
    i.add_argument("exe")
    s = sub.add_parser("sizes")
    s.add_argument("exe")
    s.add_argument("--max-kb", type=int, default=1024)
    s.add_argument("--max-growth-pct", type=float, default=10.0)
    s.add_argument("--top", type=int, default=10)
    s.add_argument("--baseline")
    s.add_argument("--symbolizer")
    c = sub.add_parser("coverage")
    c.add_argument("profdata")
    c.add_argument("profile")
    c.add_argument("scenes", nargs="*")
    args = p.parse_args()
    return {"gate": cmd_gate, "exports": cmd_exports, "instrumented": cmd_instrumented, "sizes": cmd_sizes,
            "coverage": cmd_coverage}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
