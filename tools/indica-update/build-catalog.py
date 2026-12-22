#!/usr/bin/env python3
"""Build and sign the Indica multi-release catalog (local tool, never shipped).

The signed catalog (`releases.json`, schema 1) is published on a new
single-segment branch `feed-releases`; it is not a release asset and is never
staged in the installer. Each release entry is built from an existing release
manifest (the same fields as latest.json / a catalog entry). The catalog lists
every posted non-draft Indica release with an available payload. Use
`--verify-github` in production to check the public Releases list for omissions.
"""
from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tempfile
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

EXPECTED_PUBKEY = "df891c2727a8a82d8253a4b4d0a961e536be6f2068b2d571a164a3cce1078edd"
PAYLOAD_PREFIX = "https://github.com/PoeticInsanity/Indica/releases/download/"
VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z][0-9A-Za-z.-]*)?$")
BUILD_ID_RE = re.compile(r"^[0-9a-f]{12}-[0-9]{14}$")
CHANNELS = {"stable", "rc", "experimental"}
MAX_PAYLOAD_BYTES = 128 * 1024 * 1024


def version_key(version: str):
    core, _, pre = version.partition("-")
    nums = tuple(int(part) for part in core.split("."))
    if not pre:
        return (nums, 1, ())
    ids = []
    for part in pre.split("."):
        ids.append((0, int(part)) if part.isdigit() else (1, part))
    return (nums, 0, tuple(ids))


def expected_payload_url(version: str) -> str:
    return f"{PAYLOAD_PREFIX}v{version}/indica-payload.zip"


def load_entry(path: Path, local_test: bool) -> dict:
    raw = json.loads(path.read_text(encoding="utf-8-sig"))
    required = ["version", "channel", "build_id", "published", "notes", "payload_url", "payload_sha256", "payload_size"]
    missing = [k for k in required if k not in raw]
    if missing:
        raise SystemExit(f"{path}: manifest missing {', '.join(missing)}")
    entry = {k: raw[k] for k in required}
    version = entry["version"]
    if not isinstance(version, str) or not VERSION_RE.match(version):
        raise SystemExit(f"{path}: malformed version {version!r}")
    channel = entry["channel"]
    if channel not in CHANNELS:
        raise SystemExit(f"{path}: unsupported channel {channel!r}")
    if channel == "stable" and "-" in version:
        raise SystemExit(f"{path}: stable channel cannot publish prerelease {version}")
    if not isinstance(entry["build_id"], str) or not BUILD_ID_RE.match(entry["build_id"]):
        raise SystemExit(f"{path}: malformed build_id {entry['build_id']!r}")
    if not isinstance(entry["published"], str) or not entry["published"] or len(entry["published"]) > 64 or any(ord(c) < 33 or ord(c) > 126 for c in entry["published"]):
        raise SystemExit(f"{path}: malformed published date {entry['published']!r}")
    if not isinstance(entry["notes"], str):
        raise SystemExit(f"{path}: notes must be a string")
    size = entry["payload_size"]
    if not isinstance(size, int) or not (1 <= size <= MAX_PAYLOAD_BYTES):
        raise SystemExit(f"{path}: payload_size out of range")
    sha = entry["payload_sha256"]
    if not isinstance(sha, str) or len(sha) != 64 or not re.fullmatch(r"[0-9a-fA-F]{64}", sha):
        raise SystemExit(f"{path}: malformed payload_sha256")
    entry["payload_sha256"] = sha.lower()
    url = entry["payload_url"]
    if local_test:
        if not isinstance(url, str) or not url.startswith("http://127.0.0.1:"):
            raise SystemExit(f"{path}: --local-test payload_url must start with http://127.0.0.1:")
    elif url != expected_payload_url(version):
        raise SystemExit(f"{path}: payload_url must be {expected_payload_url(version)}")
    return entry


def verify_github(catalog_entries: list[dict]) -> None:
    url = "https://api.github.com/repos/PoeticInsanity/Indica/releases?per_page=100"
    req = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json", "User-Agent": "indica-release-tool"})
    with urllib.request.urlopen(req, timeout=30) as response:
        releases = json.loads(response.read().decode("utf-8"))
    posted = {}
    for release in releases:
        if release.get("draft"):
            continue
        tag = release.get("tag_name", "")
        assets = [a for a in release.get("assets", []) if isinstance(a, dict) and a.get("name") == "indica-payload.zip"]
        if not assets or not tag.startswith("v"):
            continue
        version = tag[1:]
        if version not in posted:
            posted[version] = assets[0].get("browser_download_url", "")
    catalog = {e["version"]: e for e in catalog_entries}
    missing = sorted(set(posted) - set(catalog), key=version_key)
    extra = sorted(set(catalog) - set(posted), key=version_key)
    if missing:
        raise SystemExit(f"public Releases list has posted releases missing from catalog: {', '.join(missing)}")
    if extra:
        raise SystemExit(f"catalog lists versions not posted with indica-payload.zip: {', '.join(extra)}")
    for version, url in posted.items():
        if catalog[version]["payload_url"] != url:
            raise SystemExit(f"v{version}: catalog payload_url {catalog[version]['payload_url']} != posted asset {url}")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", action="append", required=True, help="release manifest JSON (repeat per release)")
    ap.add_argument("--signer", required=True)
    ap.add_argument("--key", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--generated", default="")
    ap.add_argument("--local-test", action="store_true", help="allow 127.0.0.1 payload URLs for local signed fixtures")
    ap.add_argument("--verify-github", action="store_true", help="also check the public GitHub Releases list for omissions (always on unless --local-test)")
    args = ap.parse_args()
    entries = [load_entry(Path(p), args.local_test) for p in args.manifest]
    versions = [e["version"] for e in entries]
    if len(set(versions)) != len(versions):
        raise SystemExit("duplicate release versions in catalog")
    entries.sort(key=lambda e: version_key(e["version"]), reverse=True)
    if not args.local_test:
        # Production catalogs must match the public Releases list so posted
        # releases with a payload asset cannot be omitted and drafts or
        # unposted entries cannot be published.
        verify_github(entries)
    unsigned = {
        "schema": 1,
        "generated": args.generated or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "releases": entries,
    }
    signer = Path(args.signer)
    pub = subprocess.run([str(signer), "pubkey", args.key], capture_output=True, text=True, check=True).stdout.strip()
    if pub != EXPECTED_PUBKEY:
        raise SystemExit(f"signer public key {pub} does not match launcher embedded key {EXPECTED_PUBKEY}")
    with tempfile.TemporaryDirectory() as td:
        u = Path(td) / "unsigned-releases.json"
        u.write_text(json.dumps(unsigned, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        out = Path(args.out)
        out.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run([str(signer), "sign-catalog", args.key, str(u), str(out)], check=True)
        subprocess.run([str(signer), "verify-catalog", pub, str(out)], check=True, stdout=subprocess.DEVNULL)
    print(f"wrote {args.out}: entries={len(entries)} versions={[e['version'] for e in entries]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
