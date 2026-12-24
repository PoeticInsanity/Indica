# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks for the Indica Setup wizard images.

  python installer/simulation/check_art.py

Verifies the 14 BMPs in installer/art against their pinned hashes, proves that none equals the stock
Coroq 1.5.0/RC1 image, checks dimensions/bit depth (24-bit large, 32-bit straight alpha small), checks
that the old Coroq copper/flame mark colours are absent and that the images regenerate byte for byte
from the Indica lockup asset through wizard_images.py.
"""
import hashlib
import pathlib
import shutil
import struct
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
INSTALLER = HERE.parent
LAUNCHER = INSTALLER.parent
ROOT = LAUNCHER.parent
ART = INSTALLER / "art"

LARGE = [(202, 386), (269, 515), (336, 643), (403, 772), (430, 824), (498, 953), (534, 1022)]
SMALL = [58, 77, 97, 116, 124, 143, 159]
NEW = {
    "wizard-202.bmp": "808b0e761afa02dfaecfd1eeef9d364e8a01dadf0685acc118e415f151ca0388",
    "wizard-269.bmp": "9d4fcd6107a581176844236796f8e8e7f5b0d549d5684b4574fe650cb65045cb",
    "wizard-336.bmp": "38b8fbac5c0be438e1da495296b5db514c8fb6ca73116d8b4eb1d0ffc1b1c226",
    "wizard-403.bmp": "1bb1541e7c3bc21efe11f44ca5d01695d0c5c38ed56eb509fc6e701240ff7eb6",
    "wizard-430.bmp": "0957ca214b00b4d58fda7f06035a164073f0a86d3fc6a14ceca8871ef3fa97ca",
    "wizard-498.bmp": "310023ec4fa2c1d350a013c35413d481bb1cef9bf03d80733be7e0d27aa27f80",
    "wizard-534.bmp": "a7cfa033a94233ea62ae3d0f954fbe5e7c42ad54ba7d3075d4c082702e7b77fe",
    "wizard-small-116.bmp": "f62edb091abe8d79ba1e4847a145827b1d0afdc7c9bc5a81117689b84c3ec1dc",
    "wizard-small-124.bmp": "c77016ba2bb6173c1efb8d7da4eebe8fae7d3fc6f24f240b706125097d5bb651",
    "wizard-small-143.bmp": "256d6d76a8b91f7eef7123690276009d479c3da4eb0ffd04c2ef568a1bf62626",
    "wizard-small-159.bmp": "4a003486451ebfa44a627a5fefa400dc6c51a974a4765717a701b72182549f6f",
    "wizard-small-58.bmp": "181d7de0e9e9a335b9a79c51ec3eff8de031e59e56145a14e08b36e007b6b1da",
    "wizard-small-77.bmp": "e49dbe35227865dd87fc73699147f629d9352c092324ae077c2b69ec307fe0a7",
    "wizard-small-97.bmp": "046abe4b14e9049cc2b5f22336d0109ac1952af1dfd662eab7c1ed50e29e115b",
}
STOCK = {
    "wizard-202.bmp": "c27f8faf3c72cc41f13bb5a6c3ef17568936eef71757681d184cc25071fee965",
    "wizard-269.bmp": "c47e4f1d9f0e97f6dd92f89bcbad193b6da03734f47530201016eb888a78934d",
    "wizard-336.bmp": "70a8dee682638893d37aee7b7b4065a294f8193f7945b28e9110de7e808b0633",
    "wizard-403.bmp": "0730b98b946fb9d214f89bcfa265b8dfb7a6e434f9dcce2ad0db6fd37bba350d",
    "wizard-430.bmp": "93c4efbb08cea7f2d3f369bcd6b0de2132c01b759f46268a16f9a41933a1f497",
    "wizard-498.bmp": "26d9d2152b80a33cdff6a3d72dd20afe6682aeeb78c4215578e4c0dad9ac6b0e",
    "wizard-534.bmp": "a1c416971db18869651e3893b3117d7d012f8b241ceb7ffa281baac7a27d4c66",
    "wizard-small-116.bmp": "b33034ac5a490cadd97624c4db717aee45772b8a5c791fe22b686be26abbf6f8",
    "wizard-small-124.bmp": "502266ed5936a4f46a70ed5db7bbc27709739ab5b27f367a94cafdd392352adc",
    "wizard-small-143.bmp": "c0485c791cb5449e8c895a760476b33649adbfc4f04c4257910fe572793b7394",
    "wizard-small-159.bmp": "ad701477a57f7d261979106199ef7599cc6aef6905f9857a75b2f863331858b0",
    "wizard-small-58.bmp": "e9a6fce11d84efbfcd5e9d831034afca1354d10542b31c0c54e7a9c4db833387",
    "wizard-small-77.bmp": "9f17ee64e1465530fa7ba074f0f5db94c596cb609dc257a8dc7434232ddca84b",
    "wizard-small-97.bmp": "cf7b609f72e863343f1fcb3e4e78d42af83742817bef7acdaa6edb4a1899b6ef",
}
COROQ_GENERATOR_TOKENS = ("coroq-logo-horizontal-on-dark.svg", "coroq-wordmark", "coroq-mark", "Coroq Setup")
LOCKUP_SHA = "926f5a1bc048e847468a99c8abec1497da86b2a70942191c18ef4fa85dedca07"


def need(ok, what):
    if not ok:
        raise AssertionError(what)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def parse(data):
    need(data[:2] == b"BM", "not a BMP")
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    bpp = struct.unpack_from("<H", data, 28)[0]
    return offset, width, height, bpp


def main():
    expected = {f"wizard-{w}.bmp": ((w, h), 24) for w, h in LARGE}
    expected.update({f"wizard-small-{s}.bmp": ((s, s), 32) for s in SMALL})
    actual = sorted(p.name for p in ART.glob("*.bmp"))
    need(actual == sorted(expected), f"installer/art BMP set changed: {actual}")
    for name, ((w, h), bpp) in expected.items():
        data = (ART / name).read_bytes()
        digest = sha256(data)
        need(digest == NEW[name], f"{name}: hash {digest} is not the approved Indica art {NEW[name]}")
        need(digest != STOCK[name], f"{name}: still the stock Coroq 1.5.0/RC1 image")
        need(sum(1 for k, v in NEW.items() if v == digest) == 1, f"{name}: duplicate art")
        offset, wd, ht, bits = parse(data)
        need((wd, abs(ht), bits) == (w, h, bpp), f"{name}: {wd}x{abs(ht)} {bits}-bit, expected {w}x{h} {bpp}-bit")
        stride = (wd * bits // 8 + 3) & ~3
        pixels = data[offset:]
        if bpp == 24:
            # None of the old Coroq copper/flame mark pixels may remain.
            for y in range(h):
                row = pixels[y * stride:y * stride + w * 3]
                for x in range(w):
                    bb, gg, rr = row[x * 3], row[x * 3 + 1], row[x * 3 + 2]
                    need((rr, gg, bb) not in ((0xD0, 0x7A, 0x3E), (0xFF, 0x8A, 0x3D)), f"{name}: old Coroq copper/flame mark colour at {x},{y}")
            distinct = {pixels[i * 3:i * 3 + 3] for i in range(0, min(len(pixels), w * 3 * h), 3)}
            need(len(distinct) > 500, f"{name}: the large image is blank or flat ({len(distinct)} colours)")
        else:
            alpha = pixels[3::4]
            need(max(alpha) == 255 and min(alpha) == 0 and any(0 < a < 255 for a in alpha), f"{name}: the small image needs a straight alpha channel with transparent and solid pixels")
    generator = (INSTALLER / "wizard_images.py").read_text(encoding="utf-8")
    for token in COROQ_GENERATOR_TOKENS:
        need(token.lower() not in generator.lower(), f"wizard_images.py still references {token}")
    need("indica-lockup-dark.svg" in generator and LOCKUP_SHA in generator, "wizard_images.py must use the pinned Indica lockup asset")
    lockup = ROOT / "engine/assets/brand/indica-lockup-dark.svg"
    need(lockup.is_file() and sha256(lockup.read_bytes()) == LOCKUP_SHA, "approved Indica lockup asset missing or changed")
    iss = (INSTALLER / "indica.iss").read_text(encoding="utf-8-sig")
    for token in ("WizardImageFile={#RepoDir}\\installer\\art\\wizard-???.bmp", "WizardSmallImageFile={#RepoDir}\\installer\\art\\wizard-small-*.bmp", "WizardImageBackColor=#07040D"):
        need(token in iss, f"indica.iss is missing {token}")
    with tempfile.TemporaryDirectory(prefix="indica-art-check-") as tmp:
        result = subprocess.run([sys.executable, str(INSTALLER / "wizard_images.py"), "--out", tmp], capture_output=True, text=True)
        need(result.returncode == 0, f"wizard_images.py failed: {result.stdout} {result.stderr}")
        for name in expected:
            need((pathlib.Path(tmp) / name).read_bytes() == (ART / name).read_bytes(), f"{name}: does not regenerate byte for byte from wizard_images.py")
    print(f"installer art checks: OK ({len(expected)} Indica BMPS: pinned hashes differ from all stock Coroq 1.5.0/RC1 images, 24-bit large, 32-bit straight-alpha small, no Coroq copper/flame mark colours, byte-identical regeneration from the pinned Indica lockup)")


if __name__ == "__main__":
    try:
        main()
    except AssertionError as error:
        print("installer art checks: FAIL -", error)
        sys.exit(1)
