# Copyright (C) 2026 the Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build the game icon used by the engine/window and game shortcuts.

Source: the user-supplied GTA VI artwork kept untouched at
engine/apps/coroq-engine/assets/game-icon.png (1024x1024 RGBA, transparent background;
sha256 074d35f2ae14a324884aca8e135c755c36cdb7d369c5d001724a9e96cc5e5497).
The full square canvas is resized for every size, so the transparent margin around
the VI letters stays and no plate is added.

Outputs (byte-identical multi-size ICO, all entries PNG-compressed RGBA):
  engine/apps/coroq-engine/assets/indica.ico  (build_branding.rs prefers it for engine + watch)
  launcher/assets/launcher/game.ico           (embedded launcher resource for game shortcuts)

The launcher/setup leaf icon (launcher/assets/launcher/indica.ico) is not touched.
"""
from __future__ import annotations

import hashlib
import io
import struct
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "engine/apps/coroq-engine/assets/game-icon.png"
SOURCE_SHA256 = "074d35f2ae14a324884aca8e135c755c36cdb7d369c5d001724a9e96cc5e5497"
TARGETS = (
    ROOT / "engine/apps/coroq-engine/assets/indica.ico",
    ROOT / "launcher/assets/launcher/game.ico",
)
SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)


def png_bytes(image: Image.Image) -> bytes:
    buffer = io.BytesIO()
    image.save(buffer, "PNG", optimize=True)
    return buffer.getvalue()


def ico_bytes(images: list[Image.Image]) -> bytes:
    blobs = [png_bytes(image) for image in images]
    header = struct.pack("<HHH", 0, 1, len(blobs))
    offset = len(header) + 16 * len(blobs)
    for image, blob in zip(images, blobs):
        header += struct.pack("<BBBBHHII", image.width % 256, image.height % 256, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    return header + b"".join(blobs)


def main() -> None:
    raw = SOURCE.read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    if digest != SOURCE_SHA256:
        raise SystemExit(f"{SOURCE}: unexpected source sha256 {digest}")
    image = Image.open(io.BytesIO(raw)).convert("RGBA")
    if image.size != (1024, 1024):
        raise SystemExit(f"{SOURCE}: expected 1024x1024, got {image.size}")
    if image.getchannel("A").getextrema()[0] != 0:
        raise SystemExit(f"{SOURCE}: expected a transparent background")
    images = [image.resize((side, side), Image.Resampling.LANCZOS) for side in SIZES]
    data = ico_bytes(images)
    for target in TARGETS:
        target.write_bytes(data)
        print(f"{target.relative_to(ROOT)}: {len(SIZES)} sizes, {len(data)} bytes, sha256 {hashlib.sha256(data).hexdigest()}")


if __name__ == "__main__":
    main()
