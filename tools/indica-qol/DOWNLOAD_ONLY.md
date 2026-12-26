# Download-on-toggle QoL catalog (Indica 0.3.1)

This is **metadata only** for two native-mod QoL entries. It is kept outside the
bundled `qol/` payload set and must never be mirrored, rehosted, cached in the
installer/release payload or offered as an installed component. The machine-
readable catalog is in [`qol-manifest.json`](qol-manifest.json) under
`download_only`, with `native_store` and `parked_addons` beside it; the same
manifest is shipped as `{app}\qol\manifest.json` so the launcher can read the
catalog without bundling any download-only bytes.

## Indica 0.3.3 enforcement (upcoming)

For the upcoming Indica 0.3.3 release, QoL OFF = NOT LOADED is enforced for every QoL row: disabled live plugins
(Fair Races, Kerosene, Spotify Radio including `.asi`, config and data) are parked outside `qol\live` in
`%LOCALAPPDATA%\Indica\qol\parked`, while Seed copy-if-absent and the enabled-row repair and reconciliation pass at startup and refresh handle only enabled rows and never
re-seed or restore disabled plugin files into `qol\live`. Native mods (Leonida Motels, Homestead) and Discord presence
run only when enabled, healthy and installed; download-on-toggle never downloads while OFF; the 0.3.2 QoL store
migrates on the next normal launch or refresh; safe or no-mods launches leave the store untouched; damaged or missing
parked files fail closed, and backups and health state are preserved.
The native store layout and catalog below are unchanged.

## Separation from the bundled installer payload

- **Bundled in the installer (`qol/live` + `qol/licenses`):** ViceHook 0.33.0
  (`ViceHook.dll`), the signed 0.33.0 Kelvaroq adapter (`ViceHookKelvaroq.dll`),
  Fair Races 0.4.1, Kerosene 0.14.1-alpha, Spotify Radio 0.3.3 (opt-in OFF).
  These remain the only entries in `components`/`bundled_components`.
- **Download-on-toggle (default OFF, not in installer/cache/payload):**
  Leonida Motels 0.8.0 and Homestead 0.4.0.
- **Parked / not offered:** Garage Homestead Add-on 0.6 (`parked_addons` only;
  never in `components` or `download_only.entries`).

## Native store layout (Reviewer-approved Option (a) in principle)

Native QoL mods live **separate from `qol\live`** in the launcher-managed
store at `%LOCALAPPDATA%\Indica\qol\native` (catalog field `native_store.path`;
equivalent qol-relative subfolder `native`). It is not shipped in the release
tree: `native_store.shipped_in_release_tree` is `false` and `qol\live` remains
exclusively the five bundled components above. The launcher creates the native
store only after a user toggles a download-only entry on, fetches the exact
official asset, verifies size/SHA-256, stages the files and asks the engine to
load the native store (engine `mods.rs` change + batched end-of-cycle PGO gate
are A1/Lead scope, not in this branch).

| Entry | Files under `%LOCALAPPDATA%\Indica\qol\native` |
| --- | --- |
| Leonida Motels 0.8.0 | `Motels.dll` with `Motels.ini` sidecar beside it (created at runtime; preserve user settings) |
| Homestead 0.4.0 | `homestead.dll` with the `Homestead\` data folder directly beside it (3,428 files) |

Toggling off must park/stop loading the native files without deleting user
saves or Homestead/Motels settings. Neither entry may appear in the Mods tab,
"Removed mods" or the "N mods on" count.

## Leonida Motels 0.8.0 (`leonida_motels`)

- Author/credit: **Leonida Motels by sjackp** - https://github.com/sjackp/leonida-motels
- Official release: https://github.com/sjackp/leonida-motels/releases/tag/v0.8.0
  (official releases page: https://github.com/sjackp/leonida-motels/releases)
- Download asset (exact URL, Windows): https://github.com/sjackp/leonida-motels/releases/download/v0.8.0/Leonida-Motels-v0.8.0.zip
  - 184,562 bytes, SHA-256 `981a59f82daa270d7e3c24122f5b961b7ec1e59f2d59ddb1c07078afe57a8990`
  - GitHub release API digest matches; the user's manual-test copy in
    `D:\Games\Mods\Indica-Leonida-Motels` (read-only observed, **not copied**)
    confirms `Motels.dll`.
- Runtime file: `Motels.dll` 369,664 bytes, SHA-256 `44c54683eeb0594d08f971ec6a44d2458cb07ef1e2aa6badd1f46171e75e66a0`.
  - Archive root also contains `README.md`, `CHANGELOG.md`, `LICENSE`, and
    `licenses/` (MinHook, NativeDB, ViceHook LICENSE/NOTICE). `Motels.ini` is
    **not** in the zip: the DLL creates it beside itself on first run; keep it
    when updating.
  - User's manual-test copy has 7 files/402,694 bytes; it omits `CHANGELOG.md`
    and names the license `LICENSE.txt` (same bytes as zip `LICENSE`).
- License: **All rights reserved** - `Copyright (c) 2026 sjackp. All rights
  reserved for original code and content. Third-party components remain under
  their respective licenses.` The source is not public; credit and link are
  required. **Never bundle, mirror, rehost or redistribute.** Download only
  from the exact official release asset; keep the downloaded LICENSE, README
  and licenses notices locally and never describe the mod as MIT.
- Needs: GTA VI Xbox Series 1.0.2.1 (build 1794606036) on Windows and native
  `.dll` mod loading; does not require ViceHook or VISE. Feature: 13 rentable
  rooms at four motels, game sleep scene/wardrobe/phone, map icons.

## Homestead 0.4.0 (`homestead`)

- Author/credit: **Homestead by svnvs** - https://git.gtahub.st/seven/homestead
- Official release: https://git.gtahub.st/seven/homestead/releases/tag/v0.4.0
  (releases page: https://git.gtahub.st/seven/homestead/releases; release id
  18386, published 2026-12-24T23:27:51Z)
- Download asset (exact official URL, Windows):
  https://git.gtahub.st/seven/homestead/releases/download/v0.4.0/Homestead-0.4.0.zip
  - 92,889,524 bytes, SHA-256 `0e594e0d3994f602b3f96b449f3374a27eb8366aa0c17a531710585a7f5b9f3a`
  - Verified against the official
    https://git.gtahub.st/seven/homestead/releases/download/v0.4.0/SHA256SUMS.txt
    (180 bytes, SHA-256 `b5cc3572f7a0b60886395f7a594991f09098466c08c61fddb7017a7494a840f4`).
  - **Select the Windows asset** `Homestead-0.4.0.zip`; do not select
    `Homestead-0.4.0-pengvin.zip` (Linux/PengVIn, 91,701,043 bytes, different
    hash) or `vehicles.jpg`.
- Archive layout: stored (uncompressed) ZIP with root `homestead.dll` and the
  `Homestead\` folder (3,428 files); extracted total 3,429 files, 92,358,448
  bytes (~88.1 MiB).
  - `homestead.dll` 36,557,824 bytes, SHA-256 `95d7ec3026a0ed2f8269cd111a2d1e612c7ec4a96bc8966e47a333ed2ff1da0b`
    (works with or without ViceHook).
  - `Homestead\` folder: 3,428 files, 55,800,624 bytes, including `CREDITS.md`
    (23,947 B, SHA-256 `2c38b60a...`), `MANIFEST.txt` (402,646 B,
    `33b2f0be...`), `README.md` (71,393 B, `d910969a...`), `THIRD-PARTY.txt`
    (140,287 B, `47d11b7f...`). Keep the entire folder beside the DLL.
  - Plan note: the plan's "88 MB" is the full extracted package (92,358,448
    bytes = 88.1 MiB), not the `Homestead\` folder alone (53.2 MiB).
  - The user's manual-test copy in `D:\Games\Mods\Indica-Homestead` (read-only
    observed, **not copied**) matches 3,429 files/92,358,448 bytes and the
    `homestead.dll` hash.
- License: **Homestead licence**, Copyright (c) 2026 svnvs; all rights reserved
  except personal play, backup copies and sharing links/screenshots/videos.
  Uploading, mirroring or passing on Homestead or any of its files (changed or
  unchanged), selling/paywalling/bundling, or removing/changing the licence or
  credits requires written permission. License text: official repo tag
  `LICENSE.md` (1,925 bytes, SHA-256
  `ffeb610186ee016b9ba82b255e193d295c5584ee3433f9e00f562b22c3fc4fdd`).
  **Never bundle, mirror, rehost or redistribute.** Download only from the
  exact official release asset; show credit/licence link and preserve
  `CREDITS.md`, `THIRD-PARTY.txt` and `README.md` from the download.
- Needs: Windows x64, GTA VI Xbox Series 1.0.2.1, native mod loader; ViceHook
  not required. Feature: buy/furnish/sell 14 homes and 20 garages; H opens the
  UI in free roam on foot. Back up saves before install/update; never touch
  saves or Homestead's generated logs/layout/owned records on update or park.

## UI/UX notes for A2 (from the catalog `ui` blocks)

- Both rows default **OFF / opt-in** and show official URL, author credit and
  exact license link before downloading. Homestead shows ~89 MB with an
  explicit size warning; Motels shows ~0.2 MB.
- Download with progress from the exact pinned asset URL only (never
  GitHub/GTAHub "latest", mirrors or alternate assets). While downloading,
  show bytes/total; allow cancel; partial files stay out of the loadable native
  store.
- Verify the archive byte size and SHA-256 before extraction, then verify the
  required runtime file hash (`Motels.dll` or `homestead.dll` + folder). Fail
  closed on any mismatch.
- Offline or HTTP error: clear Indica message, leave the toggle/state unchanged,
  no fallback to any bundled/mirrored copy. Re-enabling can retry the official
  download.
- Toggle off = park files and stop loading (0.3.3 enforces OFF = NOT LOADED);
  preserve `Motels.ini`, Homestead settings, logs, owned records and game saves.
  Never list these in the Mods tab or "N mods on".

## Parked: Garage Homestead Add-on 0.6 (`garage_homestead_addon`)

**Not included, not offered, not an approved catalog entry.** It requires
VISE 0.9.7 + vise-luau + Homestead 0.3.0, and Indica has no VISE. It is listed
only in `parked_addons` with `bundled`, `catalog_approved`, `download_offered`,
`installer_included` and `cache_included` all `false`. Only revisit if a
ViceHook 0.33 route (VISE-plugin ABI 1.8 + ViceLuau.asi, Homestead 0.3.0) is
live-verified. A local user test copy exists at
`D:\Games\Mods\Indica-GarageHomesteadAddon` (read-only observed; not copied).

## Verification status

`test_qol_payload.py` asserts the catalog pins/URLs/credits/native layouts and
that neither download-only nor parked artifact names or hashes appear in the
bundled manifest, cache (`raw/`, `qol/`), portable package entries, staged
release tree, installer script or update payload. No download-only file was
copied into the cache/repo/release and nothing was executed.
