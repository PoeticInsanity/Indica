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
TARGETS = [ROOT / "launcher/assets/launcher/indica.ico", ROOT / "engine/apps/coroq-engine/assets/indica.ico"]
SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
MARGINS = {256: 8}
GRID = 128
RING = "M 53.93 99.09 L 52.26 99.42 L 50.63 99.78 L 49.07 100.12 L 47.56 100.38 L 46.13 100.52 L 44.76 100.48 L 43.47 100.22 L 42.27 99.67 L 40.65 100.59 L 39.29 101.14 L 38.17 101.35 L 37.29 101.22 L 36.65 100.75 L 36.25 99.96 L 36.08 98.84 L 36.14 97.40 L 34.19 98.14 L 32.59 98.46 L 31.30 98.38 L 30.32 97.91 L 29.61 97.07 L 29.15 95.86 L 28.93 94.31 L 28.92 92.44 L 27.39 91.87 L 26.03 90.99 L 24.83 89.86 L 23.78 88.56 L 22.85 87.14 L 22.04 85.67 L 21.33 84.24 L 20.71 82.89 L 22.16 82.55 L 23.73 82.22 L 25.38 81.96 L 27.07 81.81 L 28.75 81.84 L 30.37 82.09 L 31.90 82.62 L 33.29 83.47 L 34.77 82.33 L 36.13 81.55 L 37.36 81.17 L 38.46 81.21 L 39.44 81.69 L 40.30 82.66 L 41.03 84.12 L 41.65 86.11 L 42.74 85.18 L 43.73 84.62 L 44.60 84.45 L 45.37 84.66 L 46.01 85.27 L 46.54 86.28 L 46.94 87.70 L 47.21 89.54 L 48.38 90.15 L 49.37 91.00 L 50.21 92.04 L 50.94 93.23 L 51.56 94.53 L 52.13 95.91 L 52.66 97.32 L 53.18 98.72 Z M 56.58 96.04 L 54.25 95.64 L 51.98 95.30 L 49.79 94.96 L 47.73 94.56 L 45.81 94.02 L 44.07 93.30 L 42.54 92.32 L 41.25 91.02 L 38.72 91.40 L 36.68 91.44 L 35.13 91.16 L 34.07 90.55 L 33.48 89.63 L 33.35 88.41 L 33.69 86.88 L 34.47 85.06 L 31.60 85.05 L 29.37 84.67 L 27.75 83.93 L 26.72 82.83 L 26.22 81.39 L 26.23 79.61 L 26.71 77.51 L 27.62 75.08 L 25.93 73.60 L 24.61 71.79 L 23.63 69.75 L 22.91 67.54 L 22.42 65.25 L 22.10 62.96 L 21.90 60.76 L 21.77 58.71 L 23.80 58.99 L 25.99 59.34 L 28.25 59.82 L 30.49 60.47 L 32.65 61.33 L 34.62 62.46 L 36.33 63.90 L 37.69 65.69 L 40.17 64.95 L 42.31 64.62 L 44.08 64.73 L 45.49 65.33 L 46.51 66.44 L 47.14 68.11 L 47.36 70.36 L 47.17 73.23 L 49.04 72.57 L 50.58 72.34 L 51.80 72.55 L 52.67 73.20 L 53.20 74.31 L 53.38 75.87 L 53.19 77.90 L 52.64 80.40 L 53.84 81.77 L 54.70 83.35 L 55.28 85.11 L 55.62 87.00 L 55.78 88.99 L 55.83 91.05 L 55.81 93.13 L 55.79 95.19 Z M 60.04 94.21 L 57.46 92.67 L 54.91 91.22 L 52.46 89.82 L 50.18 88.39 L 48.13 86.88 L 46.39 85.22 L 45.02 83.35 L 44.08 81.22 L 40.89 80.51 L 38.45 79.63 L 36.73 78.59 L 35.74 77.38 L 35.46 76.01 L 35.87 74.50 L 36.97 72.83 L 38.74 71.02 L 35.32 69.70 L 32.83 68.23 L 31.25 66.60 L 30.51 64.82 L 30.58 62.88 L 31.40 60.76 L 32.93 58.47 L 35.13 56.00 L 33.80 53.46 L 33.06 50.71 L 32.82 47.82 L 32.98 44.86 L 33.44 41.92 L 34.10 39.05 L 34.87 36.33 L 35.65 33.83 L 37.94 35.09 L 40.38 36.51 L 42.86 38.11 L 45.24 39.91 L 47.40 41.92 L 49.24 44.17 L 50.62 46.66 L 51.42 49.42 L 54.72 49.67 L 57.41 50.25 L 59.48 51.20 L 60.87 52.55 L 61.58 54.35 L 61.57 56.62 L 60.81 59.40 L 59.26 62.73 L 61.79 62.80 L 63.74 63.24 L 65.09 64.04 L 65.83 65.22 L 65.96 66.78 L 65.45 68.72 L 64.30 71.05 L 62.50 73.78 L 63.31 75.96 L 63.61 78.24 L 63.49 80.59 L 63.03 83.00 L 62.32 85.44 L 61.43 87.91 L 60.46 90.38 L 59.49 92.84 Z M 64.00 93.68 L 61.88 90.89 L 59.76 88.22 L 57.74 85.65 L 55.90 83.11 L 54.36 80.60 L 53.20 78.05 L 52.54 75.44 L 52.46 72.73 L 49.33 70.58 L 47.07 68.57 L 45.68 66.70 L 45.14 64.96 L 45.43 63.37 L 46.54 61.91 L 48.44 60.60 L 51.13 59.42 L 48.02 56.50 L 45.99 53.84 L 44.99 51.40 L 44.97 49.16 L 45.89 47.09 L 47.70 45.17 L 50.35 43.37 L 53.79 41.67 L 53.46 38.34 L 53.86 35.06 L 54.86 31.84 L 56.32 28.72 L 58.10 25.75 L 60.06 22.95 L 62.08 20.35 L 64.00 18.00 L 65.92 20.35 L 67.94 22.95 L 69.90 25.75 L 71.68 28.72 L 73.14 31.84 L 74.14 35.06 L 74.54 38.34 L 74.21 41.67 L 77.65 43.37 L 80.30 45.17 L 82.11 47.09 L 83.03 49.16 L 83.01 51.40 L 82.01 53.84 L 79.98 56.50 L 76.87 59.42 L 79.56 60.60 L 81.46 61.91 L 82.57 63.37 L 82.86 64.96 L 82.32 66.70 L 80.93 68.57 L 78.67 70.58 L 75.54 72.73 L 75.46 75.44 L 74.80 78.02 L 73.64 80.50 L 72.10 82.90 L 70.26 85.23 L 68.24 87.50 L 66.12 89.74 L 64.00 91.96 Z M 67.96 94.21 L 67.17 91.30 L 66.33 88.49 L 65.55 85.78 L 64.90 83.17 L 64.48 80.66 L 64.38 78.26 L 64.69 75.96 L 65.50 73.78 L 63.70 71.05 L 62.55 68.72 L 62.04 66.78 L 62.17 65.22 L 62.91 64.04 L 64.26 63.24 L 66.21 62.80 L 68.74 62.73 L 67.19 59.40 L 66.43 56.62 L 66.42 54.35 L 67.13 52.55 L 68.52 51.20 L 70.59 50.25 L 73.28 49.67 L 76.58 49.42 L 77.38 46.66 L 78.76 44.17 L 80.60 41.92 L 82.76 39.91 L 85.14 38.11 L 87.62 36.51 L 90.06 35.09 L 92.35 33.83 L 93.13 36.33 L 93.90 39.05 L 94.56 41.92 L 95.02 44.86 L 95.18 47.82 L 94.94 50.71 L 94.20 53.46 L 92.87 56.00 L 95.07 58.47 L 96.60 60.76 L 97.42 62.88 L 97.49 64.82 L 96.75 66.60 L 95.17 68.23 L 92.68 69.70 L 89.26 71.02 L 91.03 72.83 L 92.13 74.50 L 92.54 76.01 L 92.26 77.38 L 91.27 78.59 L 89.55 79.63 L 87.11 80.51 L 83.92 81.22 L 82.98 83.35 L 81.62 85.20 L 79.90 86.81 L 77.89 88.22 L 75.68 89.48 L 73.33 90.64 L 70.91 91.75 L 68.51 92.84 Z M 71.42 96.04 L 71.66 93.69 L 71.84 91.40 L 72.03 89.20 L 72.28 87.11 L 72.68 85.15 L 73.28 83.37 L 74.16 81.77 L 75.36 80.40 L 74.81 77.90 L 74.62 75.87 L 74.80 74.31 L 75.33 73.20 L 76.20 72.55 L 77.42 72.34 L 78.96 72.57 L 80.83 73.23 L 80.64 70.36 L 80.86 68.11 L 81.49 66.44 L 82.51 65.33 L 83.92 64.73 L 85.69 64.62 L 87.83 64.95 L 90.31 65.69 L 91.67 63.90 L 93.38 62.46 L 95.35 61.33 L 97.51 60.47 L 99.75 59.82 L 102.01 59.34 L 104.20 58.99 L 106.23 58.71 L 106.10 60.76 L 105.90 62.96 L 105.58 65.25 L 105.09 67.54 L 104.37 69.75 L 103.39 71.79 L 102.07 73.60 L 100.38 75.08 L 101.29 77.51 L 101.77 79.61 L 101.78 81.39 L 101.28 82.83 L 100.25 83.93 L 98.63 84.67 L 96.40 85.05 L 93.53 85.06 L 94.31 86.88 L 94.65 88.41 L 94.52 89.63 L 93.93 90.55 L 92.87 91.16 L 91.32 91.44 L 89.28 91.40 L 86.75 91.02 L 85.46 92.32 L 83.95 93.29 L 82.24 93.98 L 80.37 94.45 L 78.40 94.75 L 76.35 94.94 L 74.28 95.07 L 72.21 95.19 Z M 74.07 99.09 L 74.84 97.56 L 75.55 96.06 L 76.25 94.62 L 76.97 93.27 L 77.75 92.06 L 78.62 91.00 L 79.62 90.15 L 80.79 89.54 L 81.06 87.70 L 81.46 86.28 L 81.99 85.27 L 82.63 84.66 L 83.40 84.45 L 84.27 84.62 L 85.26 85.18 L 86.35 86.11 L 86.97 84.12 L 87.70 82.66 L 88.56 81.69 L 89.54 81.21 L 90.64 81.17 L 91.87 81.55 L 93.23 82.33 L 94.71 83.47 L 96.10 82.62 L 97.63 82.09 L 99.25 81.84 L 100.93 81.81 L 102.62 81.96 L 104.27 82.22 L 105.84 82.55 L 107.29 82.89 L 106.67 84.24 L 105.96 85.67 L 105.15 87.14 L 104.22 88.56 L 103.17 89.86 L 101.97 90.99 L 100.61 91.87 L 99.08 92.44 L 99.07 94.31 L 98.85 95.86 L 98.39 97.07 L 97.68 97.91 L 96.70 98.38 L 95.41 98.46 L 93.81 98.14 L 91.86 97.40 L 91.92 98.84 L 91.75 99.96 L 91.35 100.75 L 90.71 101.22 L 89.83 101.35 L 88.71 101.14 L 87.35 100.59 L 85.73 99.67 L 84.53 100.22 L 83.25 100.48 L 81.91 100.50 L 80.53 100.34 L 79.12 100.03 L 77.69 99.63 L 76.25 99.18 L 74.82 98.72 Z"
DROP = RING
COPPER = (0xE2, 0xB8, 0xFF)
FLAME = (0x6D, 0x28, 0xD9)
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
    margin = MARGINS.get(side, 0)
    scale = (side - 2 * margin) / GRID
    left = round((side - (INK[2] - INK[0]) * scale) / 2 - INK[0] * scale)
    alpha = coverage(flatten(RING, scale, (left, margin)), side, side)[..., None]
    y = np.linspace(0.0, 1.0, side)[:, None]
    top = np.array([0xE2, 0xB8, 0xFF], dtype=float)
    mid = np.array([0xB4, 0x5C, 0xFF], dtype=float)
    low = np.array([0x6D, 0x28, 0xD9], dtype=float)
    rgb = np.where(y < 0.45, top + (mid - top) * (y / 0.45), mid + (low - mid) * ((y - 0.45) / 0.55))
    rgb = np.broadcast_to(rgb, (side, side, 3))
    rgba = np.concatenate([rgb, np.clip(alpha, 0, 1) * 255], axis=2)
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
