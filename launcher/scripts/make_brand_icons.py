# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later

import io
import math
import re
import struct
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
TARGETS = [ROOT / "launcher/assets/launcher/coroq.ico", ROOT / "engine/apps/coroq-engine/assets/coroq.ico"]
SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
DROP_SHIFT = {16: 0.5}
PLATE = 64
GRID = 48
RING = "M36.5 3.51A24 24 0 1 0 22.4 47.95L26.26 35.78A12 12 0 1 1 32.64 15.67Z"
DROP = "M39.93 12.53L45.65 30.56A6 6 0 1 1 34.21 30.56Z"
COPPER = (0xD0, 0x7A, 0x3E)
SOOT = (0x14, 0x10, 0x0D)
SAMPLES = 32
TOLERANCE = 0.01
TOKEN = re.compile(r"[A-Za-z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


def quadratic(start, control, end, scale, tolerance):
    p0, p1, p2 = (np.array(p, dtype=float) for p in (start, control, end))
    bend = math.hypot(*(p0 - 2 * p1 + p2)) * scale
    count = max(1, math.ceil(math.sqrt(bend / (4 * tolerance))))
    t = np.arange(1, count + 1)[:, None] / count
    return [tuple(p) for p in (1 - t) ** 2 * p0 + 2 * (1 - t) * t * p1 + t ** 2 * p2]


def arc(start, rx, ry, rotation, large, sweep, end, scale, tolerance):
    (x1, y1), (x2, y2) = start, end
    rx, ry = abs(rx), abs(ry)
    if (x1, y1) == (x2, y2):
        return []
    if rx == 0 or ry == 0:
        return [end]
    cos, sin = math.cos(math.radians(rotation)), math.sin(math.radians(rotation))
    hx, hy = (x1 - x2) / 2, (y1 - y2) / 2
    px, py = cos * hx + sin * hy, -sin * hx + cos * hy
    excess = (px / rx) ** 2 + (py / ry) ** 2
    if excess > 1:
        rx, ry = rx * math.sqrt(excess), ry * math.sqrt(excess)
    numerator = (rx * ry) ** 2 - (rx * py) ** 2 - (ry * px) ** 2
    denominator = (rx * py) ** 2 + (ry * px) ** 2
    factor = math.sqrt(max(0.0, numerator / denominator)) * (-1 if bool(large) == bool(sweep) else 1)
    qx, qy = factor * rx * py / ry, -factor * ry * px / rx
    cx = cos * qx - sin * qy + (x1 + x2) / 2
    cy = sin * qx + cos * qy + (y1 + y2) / 2
    first = math.atan2((py - qy) / ry, (px - qx) / rx)
    delta = math.atan2((-py - qy) / ry, (-px - qx) / rx) - first
    if sweep and delta < 0:
        delta += 2 * math.pi
    elif not sweep and delta > 0:
        delta -= 2 * math.pi
    radius = max(rx, ry) * scale
    step = 2 * math.acos(1 - tolerance / radius) if radius > tolerance else math.pi / 4
    count = max(4, math.ceil(abs(delta) / step))
    t = first + delta * np.arange(1, count) / count
    xs = cx + rx * np.cos(t) * cos - ry * np.sin(t) * sin
    ys = cy + rx * np.cos(t) * sin + ry * np.sin(t) * cos
    return list(zip(xs, ys)) + [end]


def flatten(d, scale=1.0, offset=(0.0, 0.0), tolerance=TOLERANCE):
    tokens = TOKEN.findall(d)
    shapes, shape, at, command = [], [], 0, None
    x = y = 0.0
    start = (x, y)

    def take(count):
        nonlocal at
        values = [float(v) for v in tokens[at:at + count]]
        if len(values) != count:
            raise ValueError(f"path data ends inside {command}")
        at += count
        return values

    while at < len(tokens):
        if tokens[at].isalpha():
            command = tokens[at]
            at += 1
        elif command is None or command in "Zz":
            raise ValueError(f"a number without its command near token {at}")
        kind = command.upper()
        dx, dy = (x, y) if command.islower() else (0.0, 0.0)
        if kind == "Z":
            if len(shape) > 1:
                shapes.append(shape)
            x, y = start
            shape = [start]
        elif kind == "M":
            if len(shape) > 1:
                shapes.append(shape)
            px, py = take(2)
            x, y = dx + px, dy + py
            start = (x, y)
            shape = [start]
            command = "l" if command == "m" else "L"
        elif kind == "L":
            px, py = take(2)
            x, y = dx + px, dy + py
            shape.append((x, y))
        elif kind == "H":
            x = dx + take(1)[0]
            shape.append((x, y))
        elif kind == "V":
            y = dy + take(1)[0]
            shape.append((x, y))
        elif kind == "Q":
            cx, cy, px, py = take(4)
            end = (dx + px, dy + py)
            shape += quadratic((x, y), (dx + cx, dy + cy), end, scale, tolerance)
            x, y = end
        elif kind == "A":
            rx, ry, rotation, large, sweep, px, py = take(7)
            end = (dx + px, dy + py)
            shape += arc((x, y), rx, ry, rotation, large, sweep, end, scale, tolerance)
            x, y = end
        else:
            raise ValueError(f"unsupported path command {command}")
    if len(shape) > 1:
        shapes.append(shape)
    return [np.asarray(s, dtype=float) * scale + np.asarray(offset, dtype=float) for s in shapes]


def bounds(shapes):
    points = np.vstack(shapes)
    return (*points.min(axis=0), *points.max(axis=0))


def coverage(shapes, width, height, samples=SAMPLES):
    edges = np.vstack([np.hstack([s, np.roll(s, -1, axis=0)]) for s in shapes])
    edges = edges[edges[:, 1] != edges[:, 3]]
    x0, y0, x1, y1 = edges.T
    winding = np.sign(y1 - y0)
    low, high = np.minimum(y0, y1), np.maximum(y0, y1)
    slope = (x1 - x0) / (y1 - y0)
    cover = np.zeros((height, width))
    columns = np.arange(width)
    first = max(0, math.floor(low.min() * samples))
    last = min(height * samples, math.ceil(high.max() * samples))
    for row in range(first, last):
        y = (row + 0.5) / samples
        hit = (low <= y) & (y < high)
        if not hit.any():
            continue
        xs = x0[hit] + (y - y0[hit]) * slope[hit]
        order = np.argsort(xs, kind="stable")
        xs = xs[order]
        inside = np.cumsum(winding[hit][order])[:-1] != 0
        left, right = xs[:-1][inside], xs[1:][inside]
        spans = np.clip(right[:, None] - columns, 0, 1) - np.clip(left[:, None] - columns, 0, 1)
        cover[row // samples] += spans.sum(axis=0)
    return np.clip(cover / samples, 0, 1)


INK = bounds(flatten(RING + DROP))


def icon(side):
    margin = math.ceil(side * (PLATE - GRID) / (2 * PLATE) - 0.5)
    scale = (side - 2 * margin) / GRID
    left = round((side - (INK[2] - INK[0]) * scale) / 2 - INK[0] * scale)
    shapes = flatten(RING, scale, (left, margin)) + flatten(DROP, scale, (left + DROP_SHIFT.get(side, 0), margin))
    cover = coverage(shapes, side, side)[..., None]
    rgb = np.array(COPPER) * (1 - cover) + np.array(SOOT) * cover
    rgba = np.concatenate([rgb, np.full((side, side, 1), 255.0)], axis=2)
    return Image.fromarray(np.round(rgba).astype(np.uint8), "RGBA")


def dib(image):
    side = image.width
    pixels = np.asarray(image)[::-1][..., [2, 1, 0, 3]]
    mask = np.packbits(pixels[..., 3] == 0, axis=1)
    mask = np.pad(mask, ((0, 0), (0, (side + 31) // 32 * 4 - mask.shape[1])))
    body = pixels.tobytes() + mask.tobytes()
    return struct.pack("<IiiHHIIiiII", 40, side, 2 * side, 1, 32, 0, len(body), 0, 0, 0, 0) + body


def png(image):
    buffer = io.BytesIO()
    image.save(buffer, "PNG", optimize=True)
    return buffer.getvalue()


def ico(images):
    blobs = [png(image) if image.width >= 256 else dib(image) for image in images]
    header = struct.pack("<HHH", 0, 1, len(blobs))
    offset = len(header) + 16 * len(blobs)
    for image, blob in zip(images, blobs):
        header += struct.pack("<BBBBHHII", image.width % 256, image.height % 256, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    return header + b"".join(blobs)


def main():
    data = ico([icon(side) for side in SIZES])
    for target in TARGETS:
        target.write_bytes(data)
    names = ", ".join(str(target.relative_to(ROOT)) for target in TARGETS)
    print(f"{len(SIZES)} sizes ({', '.join(map(str, SIZES))}), {len(data)} bytes, written to {names}")


if __name__ == "__main__":
    main()
