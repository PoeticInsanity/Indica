#!/usr/bin/env python3
"""Build and sign an Indica update feed JSON (local tool, never shipped).

Publish the signed file as latest.json on the matching feed branch:
  experimental -> feed-experimental
  stable       -> feed-stable

Example:
  python tools/indica-update/build-feed.py --channel experimental --version 0.2.0-exp.4 \
    --build-id <build-id> --payload indica-payload.zip \
    --payload-url https://github.com/PoeticInsanity/Indica/releases/download/v0.2.0-exp.4/indica-payload.zip \
    --notes "Release notes" --key <signing-key-file> \
    --signer <indica-feed-signer.exe> --out latest.json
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
VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z][0-9A-Za-z.-]*)?$")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--channel", required=True, choices=["experimental", "stable"])
    ap.add_argument("--version", required=True)
    ap.add_argument("--build-id", required=True)
    ap.add_argument("--payload", required=True)
    ap.add_argument("--payload-url", required=True)
    ap.add_argument("--notes", default="")
    ap.add_argument("--notes-file")
    ap.add_argument("--published", default="")
    ap.add_argument("--key", required=True)
    ap.add_argument("--signer", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--local-test", action="store_true", help="allow a 127.0.0.1 payload URL for local feed tests")
    args = ap.parse_args()
    if args.version.startswith("v") or not VERSION_RE.match(args.version):
        raise SystemExit("version must look like 0.1.2 or 0.2.0 (no leading v)")
    if args.channel == "stable" and "-" in args.version:
        raise SystemExit("stable feed must not publish a prerelease version")
    if args.local_test:
        if not args.payload_url.startswith("http://127.0.0.1:"):
            raise SystemExit("--local-test payload URL must start with http://127.0.0.1:")
    else:
        if not args.payload_url.startswith(PAYLOAD_PREFIX):
            raise SystemExit(f"payload URL must start with {PAYLOAD_PREFIX}")
        if f"/download/v{args.version}/" not in args.payload_url:
            raise SystemExit(f"payload URL must point at release tag v{args.version}")
    if not args.build_id.strip():
        raise SystemExit("build id must not be empty")
    payload = Path(args.payload)
    data = payload.read_bytes()
    notes = Path(args.notes_file).read_text(encoding="utf-8") if args.notes_file else args.notes
    unsigned = {
        "schema": 1,
        "channel": args.channel,
        "version": args.version,
        "build_id": args.build_id,
        "notes": notes,
        "payload_url": args.payload_url,
        "payload_sha256": hashlib.sha256(data).hexdigest(),
        "payload_size": len(data),
        "published": args.published or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }
    signer = Path(args.signer)
    pub = subprocess.run([str(signer), "pubkey", args.key], capture_output=True, text=True, check=True).stdout.strip()
    if pub != EXPECTED_PUBKEY:
        raise SystemExit(f"signer public key {pub} does not match launcher embedded key {EXPECTED_PUBKEY}")
    with tempfile.TemporaryDirectory() as td:
        u = Path(td) / "unsigned.json"
        u.write_text(json.dumps(unsigned, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        out = Path(args.out)
        out.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run([str(signer), "sign", args.key, str(u), str(out)], check=True)
    print(f"wrote {args.out} channel={args.channel} version={args.version} payload={len(data)} bytes sha256={unsigned['payload_sha256']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
