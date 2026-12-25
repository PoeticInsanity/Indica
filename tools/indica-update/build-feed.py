#!/usr/bin/env python3
"""Build and sign an Indica update feed (schema 2, local tool, never shipped).

Targets Indica 0.3.x on the Coroq 1.5.1 base (0.3.2 is the current stable hotfix; 0.3.1 was live briefly and is superseded; 0.3.0 remains the previous stable on Coroq 1.5.0).
Publish the signed file as latest.json on the matching dedicated branch:
  rc     -> indica-update-rc
  stable -> indica-update-stable

Example:
  python tools/indica-update/build-feed.py --channel stable --version 0.3.2 \
    --build-id <build-id> --payload indica-payload.zip \
    --key <seed-hex-file> --signer <indica-feed-signer.exe> --out latest.json

The private signing seed must stay outside the repository. The signer public
key must match the launcher's embedded Ed25519 public key.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path

EXPECTED_PUBKEY = "df891c2727a8a82d8253a4b4d0a961e536be6f2068b2d571a164a3cce1078edd"
PAYLOAD_PREFIX = "https://github.com/PoeticInsanity/Indica/releases/download/"
PAYLOAD_ASSET = "indica-payload.zip"
VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:-rc\.[1-9][0-9]{0,4})?$")
BUILD_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
STAMP_RE = re.compile(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$")
MAX_PAYLOAD = 4 << 30
MAX_NOTES = 48 * 1024
CHANNELS = ("stable", "rc")


def fail(message: str) -> "None":
    print(f"error: {message}", file=sys.stderr)
    raise SystemExit(1)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--channel", required=True, choices=CHANNELS)
    parser.add_argument("--version", required=True, help="version such as 0.3.2 or 0.3.2-rc.1 (no leading v)")
    parser.add_argument("--build-id", required=True)
    parser.add_argument("--payload", required=True, help="indica-payload.zip built from the complete Coroq 1.5.1-based Indica release tree")
    parser.add_argument("--payload-url", default="", help="must be the matching Indica release download URL")
    parser.add_argument("--notes", default="")
    parser.add_argument("--notes-file", default="")
    parser.add_argument("--published", default="")
    parser.add_argument("--key", required=True, help="32-byte hex Ed25519 signing seed (outside the repository)")
    parser.add_argument("--signer", required=True, help="indica-feed-signer executable")
    parser.add_argument("--out", required=True, help="signed latest.json to commit to the channel feed branch")
    parser.add_argument("--local-test", action="store_true", help="allow a 127.0.0.1 payload URL for local feed tests")
    args = parser.parse_args()

    version = args.version
    if version.startswith("v") or not VERSION_RE.match(version):
        fail("version must look like 0.3.0 or 0.3.0-rc.2 (no leading v; rc channel accepts only -rc.N, N >= 1)")
    if int(version.split(".")[0]) != 0:
        fail("Indica release line is 0.x; upstream 1.x versions are not accepted")
    prerelease = "-" in version
    if args.channel == "stable" and prerelease:
        fail("stable feed must not publish a prerelease version")
    if args.channel == "rc" and not prerelease:
        fail("rc feed must publish a prerelease version (for example 0.3.0-rc.2)")
    if not BUILD_ID_RE.match(args.build_id):
        fail("build id must be 1-128 printable ASCII characters without spaces")
    published = args.published or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    if not STAMP_RE.match(published):
        fail("published must be UTC like 2026-12-24T12:00:00Z")
    try:
        datetime.strptime(published, "%Y-%m-%dT%H:%M:%SZ")
    except ValueError:
        fail("published is not a valid UTC date and time")

    payload_url = args.payload_url or f"{PAYLOAD_PREFIX}v{version}/{PAYLOAD_ASSET}"
    expected_url = f"{PAYLOAD_PREFIX}v{version}/{PAYLOAD_ASSET}"
    if args.local_test:
        if not re.match(r"^http://127\.0\.0\.1:[0-9]{1,5}/[^\s?#]+$", payload_url):
            fail("--local-test payload URL must be an http://127.0.0.1:<port>/... URL without query or fragment")
    elif payload_url != expected_url:
        fail(f"payload URL must be exactly {expected_url}")

    notes = args.notes
    if args.notes_file:
        notes = Path(args.notes_file).read_text(encoding="utf-8")
    if len(notes.encode("utf-8")) > MAX_NOTES:
        fail("notes are over 48 KiB")
    if "\x00" in notes:
        fail("notes must not contain NUL")
    if not notes.strip():
        fail("notes must not be empty")

    payload = Path(args.payload)
    if not payload.is_file():
        fail(f"payload not found: {payload}")
    data = payload.read_bytes()
    if not (0 < len(data) <= MAX_PAYLOAD):
        fail("payload size is out of range")
    if not zipfile_is_valid(data):
        fail(f"payload is not a valid zip: {payload}")

    signer = Path(args.signer)
    if not signer.is_file():
        fail(f"signer not found: {signer}")
    pub = subprocess.run([str(signer), "pubkey", args.key], capture_output=True, text=True)
    if pub.returncode != 0:
        fail(f"signer pubkey failed: {pub.stderr.strip()}")
    if pub.stdout.strip().lower() != EXPECTED_PUBKEY:
        fail(f"signer public key {pub.stdout.strip()} does not match launcher embedded key {EXPECTED_PUBKEY}")

    unsigned = {
        "schema": 2,
        "channel": args.channel,
        "version": version,
        "build_id": args.build_id,
        "published": published,
        "notes": notes,
        "payload_url": payload_url,
        "payload_sha256": hashlib.sha256(data).hexdigest(),
        "payload_size": len(data),
    }
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as td:
        tmp = Path(td) / "unsigned-latest.json"
        tmp.write_text(json.dumps(unsigned, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        signed = subprocess.run([str(signer), "sign", args.key, str(tmp), str(out)], capture_output=True, text=True)
        if signed.returncode != 0:
            fail(f"signer sign failed: {signed.stderr.strip()}")
        verified = subprocess.run([str(signer), "verify", EXPECTED_PUBKEY, str(out)], capture_output=True, text=True)
        if verified.returncode != 0:
            fail(f"signer verify failed: {verified.stderr.strip()}")
    print(
        f"wrote {out}: channel={args.channel} version={version} payload={len(data)} bytes "
        f"sha256={unsigned['payload_sha256']} url={payload_url}"
    )
    return 0


def zipfile_is_valid(data: bytes) -> bool:
    import io, zipfile
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as zf:
            return zf.testzip() is None and bool(zf.namelist())
    except Exception:
        return False


if __name__ == "__main__":
    raise SystemExit(main())
