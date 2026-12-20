# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "src/launcher/IconPaths.cs"
EXTRA = ("battery-low", "git-compare-arrows", "maximize", "package", "shrink", "undo-2")
NUMBER = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")
ARITY = {"M": 2, "L": 2, "H": 1, "V": 1, "C": 6, "S": 4, "Q": 4, "T": 2, "A": 7, "Z": 0}


def fmt(value):
    text = f"{float(value):.3f}".rstrip("0").rstrip(".")
    return "0" if text in ("-0", "") else text


def numbers(text):
    return [found.group(0) for found in NUMBER.finditer(text)]


def path_data(d):
    out, at, command = [], 0, None

    def skip():
        nonlocal at
        while at < len(d) and d[at] in " ,\t\r\n":
            at += 1

    def number():
        nonlocal at
        skip()
        found = NUMBER.match(d, at)
        if not found:
            raise ValueError(f"unreadable path data near {d[at:at + 12]!r}")
        at = found.end()
        return found.group(0)

    def flag():
        nonlocal at
        skip()
        if at < len(d) and d[at] in "01":
            at += 1
            return d[at - 1]
        raise ValueError(f"unreadable arc flag near {d[at:at + 12]!r}")

    while True:
        skip()
        if at >= len(d):
            break
        if d[at].isalpha():
            command = d[at]
            at += 1
            out.append("M" if command == "m" and not out else command)
            if command in "Zz":
                continue
        elif command is None or command in "Zz":
            raise ValueError("a number without its command")
        else:
            out.append(command)
        kind = command.upper()
        if kind == "A":
            v = [number(), number(), number(), flag(), flag(), number(), number()]
            out.append(f"{fmt(v[0])},{fmt(v[1])} {fmt(v[2])} {v[3]} {v[4]} {fmt(v[5])},{fmt(v[6])}")
        else:
            v = [fmt(number()) for _ in range(ARITY[kind])]
            out.append(" ".join(v[k] + "," + v[k + 1] for k in range(0, len(v), 2)) if len(v) >= 2 else v[0])
        if command in "Mm":
            command = "l" if command == "m" else "L"
    return " ".join(out)


def figure(tag, a):
    g = lambda k, default=0.0: float(a.get(k, default))
    if tag == "path":
        return path_data(a["d"])
    if tag in ("circle", "ellipse"):
        cx, cy = g("cx"), g("cy")
        rx = g("r") if tag == "circle" else g("rx")
        ry = g("r") if tag == "circle" else g("ry")
        return (f"M{fmt(cx - rx)},{fmt(cy)} A{fmt(rx)},{fmt(ry)} 0 1 0 {fmt(cx + rx)},{fmt(cy)} "
                f"A{fmt(rx)},{fmt(ry)} 0 1 0 {fmt(cx - rx)},{fmt(cy)} Z")
    if tag == "rect":
        x, y, w, h = g("x"), g("y"), g("width"), g("height")
        rx = g("rx", a.get("ry", 0))
        ry = g("ry", a.get("rx", 0))
        rx, ry = min(rx, w / 2), min(ry, h / 2)
        if rx <= 0 or ry <= 0:
            return f"M{fmt(x)},{fmt(y)} H{fmt(x + w)} V{fmt(y + h)} H{fmt(x)} Z"
        return (f"M{fmt(x + rx)},{fmt(y)} H{fmt(x + w - rx)} A{fmt(rx)},{fmt(ry)} 0 0 1 {fmt(x + w)},{fmt(y + ry)} "
                f"V{fmt(y + h - ry)} A{fmt(rx)},{fmt(ry)} 0 0 1 {fmt(x + w - rx)},{fmt(y + h)} H{fmt(x + rx)} "
                f"A{fmt(rx)},{fmt(ry)} 0 0 1 {fmt(x)},{fmt(y + h - ry)} V{fmt(y + ry)} A{fmt(rx)},{fmt(ry)} 0 0 1 {fmt(x + rx)},{fmt(y)} Z")
    if tag == "line":
        return f"M{fmt(g('x1'))},{fmt(g('y1'))} L{fmt(g('x2'))},{fmt(g('y2'))}"
    if tag in ("polyline", "polygon"):
        values = [fmt(n) for n in numbers(a["points"])]
        points = [values[k] + "," + values[k + 1] for k in range(0, len(values), 2)]
        return "M" + points[0] + " L" + " L".join(points[1:]) + (" Z" if tag == "polygon" else "")
    raise ValueError(f"no conversion for <{tag}>")


def main(package):
    package = Path(package)
    version = json.loads((package / "package.json").read_text(encoding="utf-8"))["version"]
    nodes = json.loads((package / "icon-nodes.json").read_text(encoding="utf-8"))
    names = sorted(set(re.findall(r'\{"([a-z0-9-]+)","', TARGET.read_text(encoding="utf-8"))) | set(EXTRA))
    lines = ["// SPDX-License-Identifier: ISC", "using System.Collections.Generic;", "", "namespace Coroq {",
             "internal static partial class Icons {", f'    internal const string LucideVersion = "{version}";',
             "    static readonly Dictionary<string,string> paths = new Dictionary<string,string> {"]
    for name in names:
        if name not in nodes:
            raise SystemExit(f"{name}: not in Lucide {version}")
        data = " ".join(figure(tag, attrs) for tag, attrs in nodes[name])
        lines.append(f'        {{"{name}","{data}"}},')
    lines += ["    };", "}", "}", ""]
    TARGET.write_text("\n".join(lines), encoding="utf-8", newline="\n")
    print(f"{len(names)} icons from Lucide {version} written to {TARGET.relative_to(ROOT)}")


if __name__ == "__main__":
    main(sys.argv[1])
