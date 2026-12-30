# Indica signed update feed (Coroq 1.5.1 base)

These local tools prepare the signed update feed and payload for Indica on the Coroq
1.5.1 base (Indica 0.3.3 is the current stable release; 0.3.2 remains available and is
superseded by 0.3.3; 0.3.1 was live briefly and is superseded; 0.3.0 remains the
previous stable on the Coroq 1.5.0 base). They never publish anything and never embed a
signing key. The private Ed25519 seed stays outside the repository
(maintainers only); the public key embedded in the launcher is:

    df891c2727a8a82d8253a4b4d0a961e536be6f2068b2d571a164a3cce1078edd

## Channels and branches

| Channel | Versions accepted | Feed branch | Feed URL |
| --- | --- | --- | --- |
| `stable` | `X.Y.Z` (no prerelease) | `indica-update-stable` | `https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-stable/latest.json` |
| `rc` | `-rc.N` prereleases only (N >= 1, e.g. `0.3.3-rc.1`; beta/test/exp refused) | `indica-update-rc` | `https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-rc/latest.json` |

The legacy `feed-stable`, `feed-experimental` and `feed-releases` branches are
used by old 0.1.2/0.2.0 launchers and must not be overwritten with Coroq/Indica
1.5.x payloads. The Indica 0.3.x launcher only reads schema-2 feeds from the two
branches above. A prerelease build defaults to the `rc` channel; a stable build
defaults to `stable`. An explicit channel choice in Settings > Updates is kept.
Legacy `beta`/`testers` update-channel preferences normalize to the build default.

## Release assets and roles

Every published release for the Indica 0.3.x launcher uploads these assets:

| Asset | Role |
| --- | --- |
| `IndicaSetup.exe` | installer (manual install and in-place setup update) |
| `Indica-Setup-<version>.exe` | version-named copy of the installer, when the release process names it |
| `Indica-<version>-portable.zip` | portable build |
| `RELEASE-NOTES.md` | release notes |
| `indica-payload.zip` | **required by the updater**: full signed-feed update payload built from the complete Coroq 1.5.1-based Indica release tree, including `indica-files.json` |

The updater never falls back to legacy VODKA names, unnamed assets or upstream
Coroq assets. If `indica-payload.zip` is missing or does not match the signed
feed, the update fails closed and says so.

## Steps (local preparation; publication is a separate user-approved gate)

1. Build the complete Coroq 1.5.1-based Indica 0.3.3 release tree and its
   `indica-files.json` manifest (every release file plus the manifest itself,
   SHA-256 of each file). The tree must include the Coroq 1.5.1 base binaries and
   docs (including TrueKeys in `docs/f10-controls.md`/`.fr.md`, the updated
   frame-rate/FPS docs and `docs/manual-migration.md`), `IndicaSetup.exe`,
   `native/engine-switches.txt`, the final `pipelines-series-{s,x}.cqm` manifests,
   every pinned NVIDIA Streamline runtime file from
   `launcher/scripts/package_windows.py` (including the external
   `native/streamline/nvngx_dlssnr.dll`, 266,424,944 bytes, SHA-256
   `2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f`) and the
   verified `qol/` folder.
2. Build the payload (complete Coroq 1.5.1-based 0.3.3 release tree only; never a subset/stripped tree):

   ```powershell
   python tools/indica-update/build-payload.py --tree <release-tree> `
     --version 0.3.3 --out indica-payload.zip `
     --parity-out parity-0.3.3.json
   ```

   The tool requires every Coroq 1.5.1 base/Indica component and group (launcher,
   setup, engine/watch, engine switches, manifests, runtime, docs incl. TrueKeys/
   manual migration, licenses, D3D12, shader-replace, FSR, XeSS, Streamline
   including every pinned runtime file such as `native/streamline/nvngx_dlssnr.dll`,
   benchmark, MFG-unlocker), refuses private/user-data paths, and verifies that
   `indica-files.json` lists exactly every file with matching SHA-256. The
   build tool also verifies `<tree>/qol/` against the current
   `tools/indica-qol/qol-manifest.json` byte-for-byte (including all 262 pinned
   QoL payload files in the 0.4.0 source manifest, with the Indica Purple Haze
   theme assets; the unchanged 0.3.3 release tree used 258 payload files +
   manifest, 259 tree files) and fails closed on a missing or tampered QoL tree
   (build/stage it with `tools/indica-qol/qol_payload.py` or via the portable
   package). A tree missing a pinned Streamline runtime file, 1.5.1 docs, setup
   or QoL file fails closed and no payload is written.
   `--parity-out` writes the complete per-file manifest/hash report for the parity
   audit/PGO evaluation, including `coroq_base: "1.5.1"`, `groups.qol` and the QoL
   manifest hash. `indica-payload.zip` is the full release tree (no filtering by
   updater allowlists); staging and FileRepair preserve the same manifest parity.
   The 262 bundled QoL files are ViceHook 0.33.0 + signed Kelvaroq adapter, Fair
   Races 0.4.1, Kerosene 0.14.1-alpha (with the Indica Purple Haze theme files in
   the 0.4.0 source manifest, delivered copy-if-absent and never auto-selected),
   Spotify Radio 0.3.3 and their licenses. The unchanged 0.3.3 release tree
   remains at 258 payload files + manifest (259 tree files).
   Download-only catalog entries (Leonida Motels, Homestead) and parked Garage
   Homestead Add-on are never in `qol/`, the package or the payload.

3. Upload the release assets to the matching `v<version>` GitHub release.
4. Build the signed schema-2 feed with the launcher public key checked:

   ```powershell
   python tools/indica-update/build-feed.py --channel stable --version 0.3.3 `
     --build-id <build-id> --payload indica-payload.zip `
     --notes-file <notes.md> --key <seed-hex-file> `
     --signer tools/indica-feed-signer/target/release/indica-feed-signer.exe `
     --out latest.json
   ```

5. Commit only `latest.json` on the matching feed branch (`indica-update-stable` for stable releases;
   `indica-update-rc` for prerelease builds).

The rc channel accepts only `-rc.N` (N >= 1) prerelease versions; `-beta.N`,
`-test.N`, `-exp.N` and `-rc.0` are refused by the launcher and the tools.

## Schema 2

`latest.json` has exactly these fields:

`schema` (2), `channel`, `version`, `build_id`, `published`, `notes`,
`payload_url`, `payload_sha256`, `payload_size`, `signature`.

The Ed25519 signature covers the complete canonical UTF-8 message:

```
indica-update-v2\n{schema}\n{channel}\n{version}\n{build_id}\n{published}\n{payload_url}\n{payload_sha256}\n{payload_size}\n{notes}
```

`payload_url` must be exactly
`https://github.com/PoeticInsanity/Indica/releases/download/v<version>/indica-payload.zip`.
The launcher verifies the signature over the canonical bytes before trusting
the version, channel, SHA-256, size or URL. It then verifies the payload size and
SHA-256 before staging any file. Feed reads allow no redirects; payload
downloads allow at most one redirect from that exact GitHub URL to GitHub's
asset hosts (`release-assets.githubusercontent.com` or
`objects.githubusercontent.com`).

`build-feed.py --local-test` allows an `http://127.0.0.1:<port>/...` payload URL
for local loopback tests only; it never changes the production URL rule.
