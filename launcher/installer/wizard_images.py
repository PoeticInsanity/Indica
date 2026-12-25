# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Draw the Inno Setup wizard images of Indica Setup into installer/art.

  python installer/wizard_images.py [--out DIR] [--preview DIR]

The large image (Welcome and Finished pages) is the Indica lockup (violet leaf cluster above the drawn
INDICA wordmark) on a Purple Haze soot background with soft violet and green glows. One 24-bit BMP per
size Inno Setup 6.6+ asks for at 100 to 250 % DPI. The small image (upper right corner of the other
pages) is the leaf cluster alone, 32-bit BMP with a straight alpha channel
(WizardImageAlphaFormat=defined), so it sits on the light and the dark page colours.

The geometry below is the approved Indica lockup asset engine/assets/brand/indica-lockup-dark.svg
(viewBox 640x340); the script refuses to run if its pinned SHA-256 or size changed. It never reads the
former Coroq wordmark or mark assets.
"""

import argparse
import hashlib
import json
import math
import struct
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parent
LOCKUP = REPO / "engine/assets/brand/indica-lockup-dark.svg"
LOCKUP_SHA256 = "926f5a1bc048e847468a99c8abec1497da86b2a70942191c18ef4fa85dedca07"
LOCKUP_BYTES = 6647
LARGE = [(202, 386), (269, 515), (336, 643), (403, 772), (430, 824), (498, 953), (534, 1022)]
SMALL = [58, 77, 97, 116, 124, 143, 159]
LARGE_FILL = 0.86
SMALL_FILL = 0.88
CENTER_Y = 0.45
SUPERSAMPLE = 4

LEAF_ANGLES = [-64, -43, -22, 0, 22, 43, 64]
LEAF_PATHS = [
    "M 0 2 C -3.15 -3.36 -6.93 -6.72 -6.55 -10.92 C -11.97 -14.28 -11.97 -16.80 -7.31 -18.48 C -12.85 -23.10 -11.59 -26.04 -5.80 -28.56 C -6.93 -33.60 -2.77 -38.64 0.00 -42.00 C 2.77 -38.64 6.93 -33.60 5.80 -28.56 C 11.59 -26.04 12.85 -23.10 7.31 -18.48 C 11.97 -16.80 11.97 -14.28 6.55 -10.92 C 6.93 -6.72 3.15 -3.36 0.00 -0.00 Z",
    "M 0 2 C -4.35 -4.64 -9.57 -9.28 -9.05 -15.08 C -16.53 -19.72 -16.53 -23.20 -10.09 -25.52 C -17.75 -31.90 -16.01 -35.96 -8.00 -39.44 C -9.57 -46.40 -3.83 -53.36 0.00 -58.00 C 3.83 -53.36 9.57 -46.40 8.00 -39.44 C 16.01 -35.96 17.75 -31.90 10.09 -25.52 C 16.53 -23.20 16.53 -19.72 9.05 -15.08 C 9.57 -9.28 4.35 -4.64 0.00 -0.00 Z",
    "M 0 2 C -5.55 -5.92 -12.21 -11.84 -11.54 -19.24 C -21.09 -25.16 -21.09 -29.60 -12.88 -32.56 C -22.64 -40.70 -20.42 -45.88 -10.21 -50.32 C -12.21 -59.20 -4.88 -68.08 0.00 -74.00 C 4.88 -68.08 12.21 -59.20 10.21 -50.32 C 20.42 -45.88 22.64 -40.70 12.88 -32.56 C 21.09 -29.60 21.09 -25.16 11.54 -19.24 C 12.21 -11.84 5.55 -5.92 0.00 -0.00 Z",
    "M 0 2 C -6.45 -6.88 -14.19 -13.76 -13.42 -22.36 C -24.51 -29.24 -24.51 -34.40 -14.96 -37.84 C -26.32 -47.30 -23.74 -53.32 -11.87 -58.48 C -14.19 -68.80 -5.68 -79.12 0.00 -86.00 C 5.68 -79.12 14.19 -68.80 11.87 -58.48 C 23.74 -53.32 26.32 -47.30 14.96 -37.84 C 24.51 -34.40 24.51 -29.24 13.42 -22.36 C 14.19 -13.76 6.45 -6.88 0.00 -0.00 Z",
    "M 0 2 C -5.55 -5.92 -12.21 -11.84 -11.54 -19.24 C -21.09 -25.16 -21.09 -29.60 -12.88 -32.56 C -22.64 -40.70 -20.42 -45.88 -10.21 -50.32 C -12.21 -59.20 -4.88 -68.08 0.00 -74.00 C 4.88 -68.08 12.21 -59.20 10.21 -50.32 C 20.42 -45.88 22.64 -40.70 12.88 -32.56 C 21.09 -29.60 21.09 -25.16 11.54 -19.24 C 12.21 -11.84 5.55 -5.92 0.00 -0.00 Z",
    "M 0 2 C -4.35 -4.64 -9.57 -9.28 -9.05 -15.08 C -16.53 -19.72 -16.53 -23.20 -10.09 -25.52 C -17.75 -31.90 -16.01 -35.96 -8.00 -39.44 C -9.57 -46.40 -3.83 -53.36 0.00 -58.00 C 3.83 -53.36 9.57 -46.40 8.00 -39.44 C 16.01 -35.96 17.75 -31.90 10.09 -25.52 C 16.53 -23.20 16.53 -19.72 9.05 -15.08 C 9.57 -9.28 4.35 -4.64 0.00 -0.00 Z",
    "M 0 2 C -3.15 -3.36 -6.93 -6.72 -6.55 -10.92 C -11.97 -14.28 -11.97 -16.80 -7.31 -18.48 C -12.85 -23.10 -11.59 -26.04 -5.80 -28.56 C -6.93 -33.60 -2.77 -38.64 0.00 -42.00 C 2.77 -38.64 6.93 -33.60 5.80 -28.56 C 11.59 -26.04 12.85 -23.10 7.31 -18.48 C 11.97 -16.80 11.97 -14.28 6.55 -10.92 C 6.93 -6.72 3.15 -3.36 0.00 -0.00 Z",
]
VEIN_PATHS = [
    "M 0 -0.02 L 0 -36.96 M 0 -0.20 L -6.93 -19.32 M 0 -0.20 L 6.93 -19.32 M 0 -0.40 L -5.80 -27.72 M 0 -0.40 L 5.80 -27.72",
    "M 0 -0.02 L 0 -51.04 M 0 -0.20 L -9.57 -26.68 M 0 -0.20 L 9.57 -26.68 M 0 -0.40 L -8.00 -38.28 M 0 -0.40 L 8.00 -38.28",
    "M 0 -0.02 L 0 -65.12 M 0 -0.20 L -12.21 -34.04 M 0 -0.20 L 12.21 -34.04 M 0 -0.40 L -10.21 -48.84 M 0 -0.40 L 10.21 -48.84",
    "M 0 -0.02 L 0 -75.68 M 0 -0.20 L -14.19 -39.56 M 0 -0.20 L 14.19 -39.56 M 0 -0.40 L -11.87 -56.76 M 0 -0.40 L 11.87 -56.76",
    "M 0 -0.02 L 0 -65.12 M 0 -0.20 L -12.21 -34.04 M 0 -0.20 L 12.21 -34.04 M 0 -0.40 L -10.21 -48.84 M 0 -0.40 L 10.21 -48.84",
    "M 0 -0.02 L 0 -51.04 M 0 -0.20 L -9.57 -26.68 M 0 -0.20 L 9.57 -26.68 M 0 -0.40 L -8.00 -38.28 M 0 -0.40 L 8.00 -38.28",
    "M 0 -0.02 L 0 -36.96 M 0 -0.20 L -6.93 -19.32 M 0 -0.20 L 6.93 -19.32 M 0 -0.40 L -5.80 -27.72 M 0 -0.40 L 5.80 -27.72",
]
VEIN_WIDTHS = [1.10, 1.10, 1.33, 1.55, 1.33, 1.10, 1.10]
STEM_PATH = "M 0 0 C -2 10 2 18 0 28"
WORD_PATHS = [
    "M 80 226 V 302",
    "M 120 302 V 226 L 186 302 V 226",
    "M 230 226 H 258 C 286 226 304 242 304 264 C 304 286 286 302 258 302 H 230 Z",
    "M 352 226 V 302",
    "M 466 242 C 454 230 440 224 424 224 C 398 224 388 240 388 264 C 388 288 398 304 424 304 C 440 304 454 298 466 286",
    "M 494 302 L 532 226 L 570 302 M 505 277 H 559",
]
LEAF_STOPS = [(0.0, (0xE2, 0xB8, 0xFF)), (0.45, (0xB4, 0x5C, 0xFF)), (1.0, (0x6D, 0x28, 0xD9))]
VEIN_STOPS = [(0.0, (0xC6, 0xFF, 0xB0)), (1.0, (0x4A, 0xDE, 0x80))]
INK_STOPS = [(0.0, (0xF5, 0xF3, 0xFF)), (0.40, (0xDD, 0xD6, 0xFE)), (0.75, (0xC4, 0xB5, 0xFD)), (1.0, (0xA7, 0x8B, 0xFA))]
DARK = json.loads((ROOT / "design/tokens.json").read_text(encoding="utf-8"))["color"]["dark"]


def rgb(name):
    value = DARK[name]["value"].lstrip("#")[-6:]
    return tuple(int(value[i:i + 2], 16) for i in (0, 2, 4))


SOOT = rgb("base")
ACCENT = rgb("accent")
VIOLET = rgb("violet")
TEAL = rgb("teal")
GLOWS = [
    (ACCENT, 0.24, (0.52, 0.36), (0.62, 0.30)),
    (VIOLET, 0.30, (0.32, 0.68), (0.62, 0.34)),
    (TEAL, 0.07, (0.72, 0.80), (0.46, 0.24)),
]
TOKEN = __import__("re").compile(r"[A-Za-z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


def affine_mul(outer, inner):
    a1, b1, c1, d1, e1, f1 = outer
    a2, b2, c2, d2, e2, f2 = inner
    return (a1 * a2 + c1 * b2, b1 * a2 + d1 * b2, a1 * c2 + c1 * d2, b1 * c2 + d1 * d2,
            a1 * e2 + c1 * f2 + e1, b1 * e2 + d1 * f2 + f1)


def translate(x, y):
    return (1.0, 0.0, 0.0, 1.0, x, y)


def scale(f):
    return (f, 0.0, 0.0, f, 0.0, 0.0)


def rotate(deg):
    r = math.radians(deg)
    c, s = math.cos(r), math.sin(r)
    return (c, s, -s, c, 0.0, 0.0)


def apply(matrix, point):
    a, b, c, d, e, f = matrix
    x, y = point
    return (a * x + c * y + e, b * x + d * y + f)


def leaf_matrix(angle):
    m = translate(246, 10)
    m = affine_mul(m, scale(1.16))
    m = affine_mul(m, translate(64, 108))
    m = affine_mul(m, rotate(angle))
    m = affine_mul(m, translate(0, -14))
    return m


def cubic(p0, p1, p2, p3, steps=24):
    out = []
    for i in range(1, steps + 1):
        t = i / steps
        u = 1 - t
        out.append((u ** 3 * p0[0] + 3 * u * u * t * p1[0] + 3 * u * t * t * p2[0] + t ** 3 * p3[0],
                    u ** 3 * p0[1] + 3 * u * u * t * p1[1] + 3 * u * t * t * p2[1] + t ** 3 * p3[1]))
    return out


def flatten(path):
    """Return subpaths of absolute M/L/H/V/C/Z path data as lists of points."""
    tokens = TOKEN.findall(path)
    paths, current, at = [], [], 0
    x = y = 0.0
    start = (0.0, 0.0)
    command = None

    def take(n):
        nonlocal at
        values = [float(v) for v in tokens[at:at + n]]
        if len(values) != n:
            raise ValueError("path data ends early")
        at += n
        return values

    while at < len(tokens):
        if tokens[at].isalpha():
            command = tokens[at]
            at += 1
        if command is None:
            raise ValueError("bad path data")
        kind = command.upper()
        if command != kind:
            raise ValueError("only absolute path commands are used")
        if kind == "M":
            if len(current) > 1:
                paths.append(current)
            x, y = take(2)
            start = (x, y)
            current = [(x, y)]
            command = "L"
        elif kind == "L":
            x, y = take(2)
            current.append((x, y))
        elif kind == "H":
            x = take(1)[0]
            current.append((x, y))
        elif kind == "V":
            y = take(1)[0]
            current.append((x, y))
        elif kind == "C":
            c1x, c1y, c2x, c2y, px, py = take(6)
            current += cubic((x, y), (c1x, c1y), (c2x, c2y), (px, py))
            x, y = px, py
        elif kind == "Z":
            if len(current) > 1 and current[-1] != start:
                current.append(start)
        else:
            raise ValueError(f"unsupported path command {command}")
    if len(current) > 1:
        paths.append(current)
    return paths


def gradient_colors(t, stops):
    t = np.clip(t, 0.0, 1.0)
    out = np.zeros(t.shape + (3,), dtype=np.float64)
    for i in range(len(stops) - 1):
        t0, c0 = stops[i]
        t1, c1 = stops[i + 1]
        mask = (t >= t0) & (t <= t1) if i == len(stops) - 2 else (t >= t0) & (t < t1)
        u = np.clip((t - t0) / (t1 - t0), 0.0, 1.0)[..., None]
        out = np.where(mask[..., None], np.array(c0) * (1 - u) + np.array(c1) * u, out)
    return out


def coverage(polygons, width, height, samples=8):
    """Anti-aliased nonzero winding coverage of closed polygons in pixel coordinates."""
    edges = []
    for poly in polygons:
        pts = np.asarray(poly, dtype=np.float64)
        if len(pts) < 3:
            continue
        edges.append(np.hstack([pts, np.roll(pts, -1, axis=0)]))
    if not edges:
        return np.zeros((height, width), dtype=np.float64)
    edges = np.vstack(edges)
    edges = edges[edges[:, 1] != edges[:, 3]]
    x0, y0, x1, y1 = edges.T
    winding = np.sign(y1 - y0)
    low, high = np.minimum(y0, y1), np.maximum(y0, y1)
    slope = (x1 - x0) / (y1 - y0)
    cover = np.zeros((height, width), dtype=np.float64)
    columns = np.arange(width)
    first = max(0, math.floor(low.min() * samples))
    last = min(height * samples, math.ceil(high.max() * samples))
    for row in range(first, last):
        yy = (row + 0.5) / samples
        hit = (low <= yy) & (yy < high)
        if not hit.any():
            continue
        xs = x0[hit] + (yy - y0[hit]) * slope[hit]
        order = np.argsort(xs, kind="stable")
        xs = xs[order]
        inside = np.cumsum(winding[hit][order])[:-1] != 0
        left, right = xs[:-1][inside], xs[1:][inside]
        spans = np.clip(right[:, None] - columns, 0, 1) - np.clip(left[:, None] - columns, 0, 1)
        cover[row // samples] += spans.sum(axis=0)
    return np.clip(cover / samples, 0, 1)


def view_to_pixels(matrix, view):
    def convert(point):
        vx, vy = apply(matrix, point)
        px = (vx - view["left"]) * view["scale"] + view["x"]
        py = (vy - view["top"]) * view["scale"] + view["y"]
        return (px, py)
    return convert


def stroke_mask(polylines, width, height, thickness, ss=SUPERSAMPLE):
    big = Image.new("L", (width * ss, height * ss), 0)
    draw = ImageDraw.Draw(big)
    t = max(1.0, thickness * ss)
    radius = t / 2.0
    for line in polylines:
        if len(line) < 2:
            continue
        points = [(x * ss, y * ss) for x, y in line]
        draw.line(points, fill=255, width=max(1, int(round(t))), joint="curve")
        for x, y in points:
            draw.ellipse((x - radius, y - radius, x + radius, y + radius), fill=255)
    if ss == 1:
        return np.asarray(big, dtype=np.float64) / 255.0
    small = big.resize((width, height), Image.Resampling.BOX)
    return np.asarray(small, dtype=np.float64) / 255.0


def background(width, height):
    y, x = np.mgrid[0:height, 0:width].astype(np.float64)
    x = (x + 0.5) / width
    y = (y + 0.5) / height
    colour = np.empty((height, width, 3), dtype=np.float64)
    colour[:] = SOOT
    for tint, alpha, (cx, cy), (rx, ry) in GLOWS:
        d = np.sqrt(((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2)
        a = alpha * np.clip(1 - d, 0, 1) ** 1.5
        colour = colour * (1 - a[..., None]) + np.array(tint) * a[..., None]
    return colour


def lockup_geometry():
    leaves = []
    for angle, path in zip(LEAF_ANGLES, LEAF_PATHS):
        matrix = leaf_matrix(angle)
        leaves.append((angle, matrix, flatten(path)))
    word = []
    for path in WORD_PATHS:
        word.append(flatten(path))
    return leaves, word


LEAVES, WORD = lockup_geometry()
STEM = flatten(STEM_PATH)
VEINS = [flatten(path) for path in VEIN_PATHS]


def bounds_of_points(points):
    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    return min(xs), min(ys), max(xs), max(ys)


def lockup_bounds():
    all_points = []
    for angle, matrix, polys in LEAVES:
        all_points += [apply(matrix, p) for poly in polys for p in poly]
    for poly in STEM:
        all_points += [apply(leaf_matrix(0), p) for p in poly]
    for shape in WORD:
        for poly in shape:
            all_points += [(p[0] - 5, p[1]) for p in poly]
    return bounds_of_points(all_points)


def layout(width, height, bounds, fill):
    left, top, right, bottom = bounds
    scale_factor = width * fill / (right - left)
    height_limit = height * fill / (bottom - top)
    scale_factor = min(scale_factor, height_limit)
    x_center = width / 2.0
    y_center = height * CENTER_Y
    return {"left": left, "top": top, "scale": scale_factor,
            "x": x_center - (right - left) / 2.0 * scale_factor,
            "y": y_center - (bottom - top) / 2.0 * scale_factor}


def render_lockup(width, height, view, include_word=True):
    """Return premultiplied RGB (float 0..255) and alpha for the lockup over transparency."""
    colour = np.zeros((height, width, 3), dtype=np.float64)
    alpha = np.zeros((height, width, 1), dtype=np.float64)
    gy, gx = np.mgrid[0:height, 0:width].astype(np.float64)

    def over(fill_colour, cover):
        nonlocal colour, alpha
        c = cover[..., None]
        colour = fill_colour * c + colour * (1 - c)
        alpha = c + alpha * (1 - c)

    for angle, matrix, polys in LEAVES:
        pixel_polys = []
        all_pts = []
        for poly in polys:
            converted = [view_to_pixels(matrix, view)(p) for p in poly]
            pixel_polys.append(converted)
            all_pts += converted
        x0, y0, x1, y1 = bounds_of_points(all_pts)
        x0, y0, x1, y1 = max(0, x0), max(0, y0), min(width, x1), min(height, y1)
        if x1 <= x0 or y1 <= y0:
            continue
        w = int(math.ceil(x1 - x0)) + 1
        h = int(math.ceil(y1 - y0)) + 1
        ox, oy = int(math.floor(x0)), int(math.floor(y0))
        w = min(w, width - ox)
        h = min(h, height - oy)
        local = [[(px - ox, py - oy) for px, py in poly] for poly in pixel_polys]
        cover = coverage(local, w, h)
        ys = gy[oy:oy + h, ox:ox + w]
        xs = gx[oy:oy + h, ox:ox + w]
        t = 0.25 * np.clip((xs - x0) / max(1e-6, (x1 - x0)), 0, 1) + np.clip((ys - y0) / max(1e-6, (y1 - y0)), 0, 1)
        t /= 1.25
        fill = gradient_colors(t, LEAF_STOPS)
        c = cover[..., None]
        region_c = colour[oy:oy + h, ox:ox + w]
        region_a = alpha[oy:oy + h, ox:ox + w]
        region_c[:] = fill * c + region_c * (1 - c)
        region_a[:] = c + region_a * (1 - c)

    green_polylines = []
    for index, (path_shapes, width_units) in enumerate(zip(VEINS, VEIN_WIDTHS)):
        matrix = leaf_matrix(LEAF_ANGLES[index])
        thickness = max(1.0, width_units * 1.16 * view["scale"])
        segment_mask = Image.new("L", (width, height), 0)
        # Draw all veins of this leaf at one thickness, then composite; simpler: gather per-leaf masks.
        lines = [[view_to_pixels(matrix, view)(p) for p in poly] for poly in path_shapes]
        mask = stroke_mask(lines, width, height, thickness)
        t = np.clip(((gx / max(1, width)) * 0.2 + (gy / max(1, height)) * 0.8), 0, 1)
        fill = gradient_colors(t, VEIN_STOPS)
        over(fill, mask * 0.92)
    stem_matrix = leaf_matrix(0)
    stem_lines = [[view_to_pixels(stem_matrix, view)(p) for p in poly] for poly in STEM]
    stem_mask = stroke_mask(stem_lines, width, height, max(1.0, 3.2 * 1.16 * view["scale"]))
    t = np.clip((gx / max(1, width)) * 0.2 + (gy / max(1, height)) * 0.8, 0, 1)
    over(gradient_colors(t, VEIN_STOPS), stem_mask * 0.92)

    if include_word:
        word_matrix = translate(-5, 0)
        lines = []
        for path_shapes in WORD:
            for poly in path_shapes:
                lines.append([view_to_pixels(word_matrix, view)(p) for p in poly])
        thick = max(1.0, 15.0 * view["scale"])
        mask = stroke_mask(lines, width, height, thick)
        x0, _, x1, _ = bounds_of_points([p for line in lines for p in line])
        t = np.clip((gx - x0) / max(1e-6, (x1 - x0)), 0, 1)
        over(gradient_colors(t, INK_STOPS), mask)
    return colour, alpha


def large_image(width, height):
    bounds = lockup_bounds()
    view = layout(width, height, bounds, LARGE_FILL)
    base = background(width, height)
    colour, alpha = render_lockup(width, height, view, True)
    combined = colour + base * (1 - alpha)
    return Image.fromarray(np.clip(np.round(combined), 0, 255).astype(np.uint8), "RGB")


def small_image(side):
    all_points = []
    for angle, matrix, polys in LEAVES:
        all_points += [apply(matrix, p) for poly in polys for p in poly]
    for poly in STEM:
        all_points += [apply(leaf_matrix(0), p) for p in poly]
    bounds = bounds_of_points(all_points)
    view = layout(side, side, bounds, SMALL_FILL)
    colour, alpha = render_lockup(side, side, view, False)
    straight = colour / np.maximum(alpha, 1e-9)
    straight = np.where(alpha > 1e-6, straight, 0.0)
    rgba = np.concatenate([straight, alpha * 255.0], axis=2)
    return Image.fromarray(np.clip(np.round(rgba), 0, 255).astype(np.uint8), "RGBA")


def write_bmp(path, image):
    rgba = image.mode == "RGBA"
    bits = 32 if rgba else 24
    width, height = image.size
    stride = (width * bits // 8 + 3) & ~3
    rows = []
    pixels = np.asarray(image)
    for y in range(height - 1, -1, -1):
        row = pixels[y]
        data = row[:, [2, 1, 0, 3]] if rgba else row[:, [2, 1, 0]]
        raw = data.astype(np.uint8).tobytes()
        rows.append(raw + b"\0" * (stride - len(raw)))
    body = b"".join(rows)
    if rgba:
        info = struct.pack("<IiiHHIIiiII", 124, width, height, 1, bits, 3, len(body), 3780, 3780, 0, 0)
        info += struct.pack("<IIIII", 0x00FF0000, 0x0000FF00, 0x000000FF, 0xFF000000, 0x73524742)
        info += b"\0" * 48 + struct.pack("<IIII", 4, 0, 0, 0)
    else:
        info = struct.pack("<IiiHHIIiiII", 40, width, height, 1, bits, 0, len(body), 3780, 3780, 0, 0)
    header = struct.pack("<2sIHHI", b"BM", 14 + len(info) + len(body), 0, 0, 14 + len(info))
    path.write_bytes(header + info + body)


def check_lockup():
    if not LOCKUP.is_file():
        raise SystemExit(f"missing Indica lockup asset: {LOCKUP}")
    data = LOCKUP.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    if len(data) != LOCKUP_BYTES or digest != LOCKUP_SHA256:
        raise SystemExit(f"{LOCKUP}: expected the approved Indica lockup ({LOCKUP_BYTES} bytes sha256 {LOCKUP_SHA256}), got {len(data)} bytes sha256 {digest}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=Path, default=ROOT / "installer/art")
    parser.add_argument("--preview", type=Path, help="also write PNG previews here (not shipped)")
    args = parser.parse_args()
    check_lockup()
    args.out.mkdir(parents=True, exist_ok=True)
    if args.preview:
        args.preview.mkdir(parents=True, exist_ok=True)
    for width, height in LARGE:
        image = large_image(width, height)
        write_bmp(args.out / f"wizard-{width}.bmp", image)
        if args.preview:
            image.save(args.preview / f"wizard-{width}.png")
    for side in SMALL:
        image = small_image(side)
        write_bmp(args.out / f"wizard-small-{side}.bmp", image)
        if args.preview:
            image.save(args.preview / f"wizard-small-{side}.png")
    print(f"{len(LARGE)} large and {len(SMALL)} small Indica wizard images in {args.out}")


if __name__ == "__main__":
    main()
