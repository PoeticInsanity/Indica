# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Draw the Inno Setup wizard images of Indica Setup into installer/art.

  python installer/wizard_images.py

The large image (Welcome and Finished pages) is the stacked brand block on soot: the Indica leaf mark above the INDICA
wordmark, under the identity's three glows. One 24-bit BMP per size Inno Setup 6.6+ asks for at 100 to 250 % DPI. The
small image (upper right corner of the other pages) is the mark alone, 32-bit BMP with a straight alpha channel
(WizardImageAlphaFormat=defined), so it sits on the light and the dark page colours. The mark and the wordmark are the
identity's vector paths, rasterized by scripts/make_brand_icons.py: the mark is two-tone, copper ring and flame drop,
when drawn at 48 px or more, copper alone below.
"""

import argparse
import importlib.util
import json
import re
import struct
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
LARGE = [(202, 386), (269, 515), (336, 643), (403, 772), (430, 824), (498, 953), (534, 1022)]
SMALL = [58, 77, 97, 116, 124, 143, 159]
DARK = json.loads((ROOT / "design/tokens.json").read_text(encoding="utf-8"))["color"]["dark"]
MARK_WIDTH = 0.56
SMALL_MARK = 0.86
WORD_CAP = 0.065
CAP_TOP = 33.55
BASELINE = 102.3
CAP_BOTTOM = 103.5
WORDMARK_ASSET = "indica-wordmark-horizontal-on-dark.svg"
WORDMARK = re.findall(r' d="([^"]+)"', (ROOT.parent / "engine/assets/brand" / WORDMARK_ASSET).read_text(encoding="utf-8"))[-1]


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


BRAND = load("make_brand_icons")


def rgb(name):
    value = DARK[name]["value"].lstrip("#")[-6:]
    return tuple(int(value[i:i + 2], 16) for i in (0, 2, 4))


SOOT = rgb("base")
VAPOUR = rgb("ink")
COPPER = rgb("copper")
FLAME = rgb("accent")
GLOWS = [
    (rgb("copper"), 0.30, (0.50, 0.33), (0.95, 0.30)),
    (rgb("accent"), 0.20, (0.28, 0.88), (0.85, 0.22)),
    (rgb("teal"), 0.12, (0.92, 0.64), (0.70, 0.24)),
]
INK_LEFT, INK_TOP, INK_RIGHT, INK_BOTTOM = BRAND.INK
WORD_INK = BRAND.bounds(BRAND.flatten(WORDMARK))


def soot_with_glows(width, height):
    y, x = np.mgrid[0:height, 0:width].astype(np.float64)
    x = (x + 0.5) / width
    y = (y + 0.5) / height
    rgb = np.empty((height, width, 3))
    rgb[:] = SOOT
    for colour, alpha, (cx, cy), (rx, ry) in GLOWS:
        t = np.sqrt(((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2)
        a = alpha * np.clip(1 - t / 0.72, 0, 1)
        rgb = rgb * (1 - a[..., None]) + np.array(colour) * a[..., None]
    return rgb


def mark_layers(box, origin, width, height):
    scale = box / BRAND.GRID
    drop = FLAME if box >= BRAND.GRID else COPPER
    return [(colour, BRAND.coverage(BRAND.flatten(path, scale, origin), width, height))
            for colour, path in ((COPPER, BRAND.RING), (drop, BRAND.DROP))]


def over(colour, alpha, layers):
    for fill, cover in layers:
        cover = cover[..., None]
        colour = colour * (1 - cover) + np.array(fill) * cover
        alpha = alpha * (1 - cover) + cover
    return colour, alpha


def pixels(values, mode):
    return Image.fromarray(np.clip(np.round(values), 0, 255).astype(np.uint8), mode)


def large_image(width, height):
    ink_width = INK_RIGHT - INK_LEFT
    box = round(width * MARK_WIDTH * BRAND.GRID / ink_width)
    scale = box / BRAND.GRID
    word = round(width * WORD_CAP) / (BASELINE - CAP_TOP)
    word_left, word_top, word_right, _ = WORD_INK
    word_bottom = CAP_BOTTOM
    gap = round(box / 8 * 1.4)
    block = box + gap + (word_bottom - word_top) * word
    top = round(height * 0.42 - block / 2)
    left = round((width - ink_width * scale) / 2 - INK_LEFT * scale)
    capline = round(top + box + gap + (CAP_TOP - word_top) * word)
    origin = ((width - (word_right - word_left) * word) / 2 - word_left * word, capline - CAP_TOP * word)
    layers = mark_layers(box, (left, top), width, height)
    layers.append((VAPOUR, BRAND.coverage(BRAND.flatten(WORDMARK, word, origin), width, height)))
    colour, _ = over(soot_with_glows(width, height), np.ones((height, width, 1)), layers)
    return pixels(colour, "RGB")


def small_image(side):
    ink_width, ink_height = INK_RIGHT - INK_LEFT, INK_BOTTOM - INK_TOP
    box = round(side * SMALL_MARK * BRAND.GRID / max(ink_width, ink_height))
    scale = box / BRAND.GRID
    left = round((side - ink_width * scale) / 2 - INK_LEFT * scale)
    top = round((side - ink_height * scale) / 2 - INK_TOP * scale)
    layers = mark_layers(box, (left, top), side, side)
    colour, alpha = over(np.zeros((side, side, 3)), np.zeros((side, side, 1)), layers)
    straight = colour / np.maximum(alpha, 1e-9)
    return pixels(np.concatenate([straight, alpha * 255], axis=2), "RGBA")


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


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=Path, default=ROOT / "installer/art")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    for width, height in LARGE:
        write_bmp(args.out / f"wizard-{width}.bmp", large_image(width, height))
    for side in SMALL:
        write_bmp(args.out / f"wizard-small-{side}.bmp", small_image(side))
    print(f"{len(LARGE)} large and {len(SMALL)} small wizard images in {args.out}")


if __name__ == "__main__":
    main()
