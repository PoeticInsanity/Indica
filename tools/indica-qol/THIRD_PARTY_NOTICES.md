# Indica 0.3.1 QoL payloads - third-party notices and provenance

Indica 0.3.1 bundles four optional Quality-of-Life components (and the signed
ViceHook/Kelvaroq adapter) inside the installer under `{app}\qol` so they can be
installed offline. The launcher seeds the managed store from `{app}\qol\live`
to `%LOCALAPPDATA%\Indica\qol\live`; files are not listed in the Mods tab.
The machine-readable pins (source URLs, archive hashes, every release file
hash, defaults and seed policies) are in
[`qol-manifest.json`](qol-manifest.json). The 0.4.0 source manifest also pins
the Indica Purple Haze Kerosene theme (four payload paths; see below); the
shared 0.3.3 payload, cache and release tree remain unchanged.

The payload archives themselves are **not committed to this repository**. They
live in the external pinned cache `<qol-cache-dir>` (resolved with
`--cache <dir>`, `INDICA_QOL_CACHE=<dir>`, or the default sibling
`payload-cache\indica-0.3.1-qol` lookup):
`raw/` holds the official archives, `qol/` the extracted files and
`manifest.json`/`retrieval.json` the pins and retrieval record. Packaging
scripts refuse to build when the cache is missing or any pinned byte differs.

Every bundled component is MIT-licensed. The complete upstream license and
notice files are shipped unchanged inside the release tree at `qol/licenses/`.

| Component | Version | Default | License / copyright | Official source |
| --- | --- | --- | --- | --- |
| ViceHook (hook core) | 0.33.0 | ON | MIT, Copyright (c) 2026 Ethan Aldrich | https://github.com/0x000NULL/vicehook/releases/tag/v0.33.0 |
| ViceHook Kelvaroq/Coroq adapter | 0.33.0 loader | ON (with ViceHook) | MIT, Copyright (c) 2026 Ethan Aldrich | https://github.com/0x000NULL/vicehook/releases/tag/v0.33.0 |
| Fair Races | 0.4.1 | ON | MIT, Copyright (c) 2026 Glenn McClelland | Local zip from the project page (https://gta6-mods.fr/en/fair-races/) |
| Kerosene | 0.14.1-alpha | ON | MIT, Copyright (c) 2026 ACDevkit and the Kerosene contributors | https://github.com/ACDevkit/Kerosene/releases/tag/v0.14.1-alpha |
| Spotify Radio (`vi_radio.asi`) | 0.3.3 | OFF (opt-in) | MIT, Copyright (c) 2026 c4k3ss | https://github.com/c4k3ss/GTA-VI-Spotify-Radio/releases/tag/v0.3.3 |

## Pinned archives (re-fetched 2026-12-25 UTC)

| Archive | Bytes | SHA-256 |
| --- | ---: | --- |
| `ViceHook-0.33.0-windows-x64.zip` | 17,366,308 | `fe1a0c6b2d06091e6fbbc8fbf82490d1c0173b8677d25c5ce14e82376d687aa3` |
| `ViceHook-loader-0.33.0-x64.zip` | 181,400 | `b82f0e6d128ec3db7276819ee958c196e37d1249c3908caba0731f5ed041d3ac` |
| `FairRaces-0-4-1.zip` (local) | 173,138 | `17dc19b2c109dbfdbf6b70ffb07c43b4bf42b505b63566ce66b5751edb41cbb8` |
| `Kerosene-0.14.1-alpha-larp.zip` | 10,674,423 | `cdd5b6b7faf4a0910d88f38998e672f046ccd4d1078aecd63ff1d76476922c6d` |
| `vi_radio.zip` (Spotify Radio) | 513,171 | `5c2dad7fb0f85a396c52df0cb9ade1db6d9668092d4ff58827868a24e534faaf` |

Official vendor checksum files (also cached and verified by
`qol_payload.py`) match those archive hashes. The Spotify tag `LICENSE` and
`README.md` are pinned separately because `vi_radio.zip` contains only
`vi_radio.asi`.

## What ships inside `qol/`

- `qol/live/` - one flat runtime folder:
  - `ViceHook.dll` 0.33.0 (Authenticode signed by Ethan Aldrich)
  - `ViceHookKelvaroq.dll` (official 0.33.0 loader adapter, 193,808 bytes,
    `kelvaroq_on_title_mapped`; targets ViceHook 0.33.0)
  - `ViceHook.ini` seed: `console_key=none`, `reload_key=none`, `[updates] check=0`
  - `Kerosene.asi` 0.14.1-alpha and `Kerosene/` data files
  - `Kerosene/settings.ini` seed: `menu_key=F4` only; every other hotkey and
    pad binding is `none`, and `update_check=0`, `workshop_consent=0`,
    `workshop_enabled=0`, `workshop_check_start=0`, `workshop_auto_themes=0`
    (upstream would otherwise default to F7 on a `coroq-engine.exe` process,
    enable extra hotkeys and pad combos, and perform update/workshop checks)
  - `FairRaces.asi` 0.4.1 and its unchanged `FairRaces.ini`
  - `vi_radio.asi` 0.3.3 and `vi_radio.toml` seed: `auto_update = false`,
    `auto_update_rc = false`, `controller_skip = false`, `album_art = true`
  - Indica Purple Haze theme files (0.4.0 source payload; not in 0.3.3):
    `Kerosene/themes/indica-purple-haze.ini`, `Kerosene/themes/indica-logo.png`,
    `Kerosene/themes/indica-purple-haze-credits.txt`; copy-if-absent delivery,
    manual selection only and no auto-selection
- `qol/licenses/` - upstream notices and license texts kept byte-for-byte:
  - `ViceHook/LICENSE`, `ViceHook/NOTICE.md`, `ViceHook/LOADER.md`
  - `FairRaces/LICENSE`, `FairRaces/README.md`
  - `Kerosene/Kerosene-LICENSE.txt`, `Kerosene/SDL3-LICENSE.txt`,
    `Kerosene/THIRD-PARTY.txt`, `Kerosene/ViceHook-LICENSE.txt`,
    `Kerosene/ViceHook-NOTICE.md`
  - `Indica-Purple-Haze/CREDITS.txt` (0.4.0 source payload; same bytes as the
    theme credits file; not in 0.3.3)
  - `Spotify/LICENSE`, `Spotify/README.md`
- `qol/manifest.json` - the pinned manifest above, copied byte-for-byte from
  `tools/indica-qol/qol-manifest.json`.

`ViceHook/NOTICE.md` is shipped alongside `ViceHook/LICENSE` as ViceHook
requires for its binaries; it retains the notices for MinHook, the GTA VI
NativeDB names, Lua/Luau and the other material in ViceHook. Kerosene's
`THIRD-PARTY.txt` and `SDL3-LICENSE.txt` are preserved as shipped by Kerosene
even though Indica deliberately does not bundle Kerosene's old ViceHook 0.27.0,
its XInput proxy loader, SDL3.dll, or the network `update.*`/`install.*`
scripts. Indica supplies signed ViceHook 0.33.0 and the matching 0.33.0 adapter
instead.

## Data and privacy notes from upstream

- **Kerosene** defaults to checking GitHub/its mirror for updates at game
  start (`update_check=1`). The seed sets `update_check=0`,
  `workshop_consent=0`, `workshop_enabled=0`, `workshop_check_start=0` and
  `workshop_auto_themes=0`, and turns every hotkey/pad binding off except
  `menu_key=F4`; the launcher's QoL store must keep those effective and
  never rewrite user `settings.ini` (see the theme contract in
  `tools/indica-qol/README.md`).
- **Spotify Radio** defaults to `auto_update = on`. The bundled
  `vi_radio.toml` seed turns stable and RC auto-updates off. It requires the
  Spotify desktop app (Free or Premium) and Windows 11 and is opt-in (default
  off). Its upstream README notes antivirus/audio-capture questions and that
  upstream tested larp/LMB/VODKA/VISE layers.
- **ViceHook** update check is off via `ViceHook.ini` (`[updates] check=0`);
  its console/reload hotkeys are set to `none` so Kerosene's F4 is the only
  bundled hook hotkey.

### Indica Purple Haze theme (0.4.0 source payload; not shipped in 0.3.3)

The 0.4.0 source manifest pins the Indica Purple Haze Kerosene theme and
`qol_payload.py` emits its files from `tools/indica-qol/indica-purple-haze/`:
`live/Kerosene/themes/indica-purple-haze.ini`,
`live/Kerosene/themes/indica-logo.png`,
`live/Kerosene/themes/indica-purple-haze-credits.txt` and
`licenses/Indica-Purple-Haze/CREDITS.txt`. The source manifest now has 262
files / 27,759,037 bytes (249 live, 13 license; 263 release-tree files with the
manifest). The shared 0.3.3 payload cache, manifest and release artifacts are
unchanged; no theme file is in the 0.3.3 payload, `qol/` tree, installer or
cache. Kerosene 0.14.1-alpha remains MIT, Copyright (c) 2026 ACDevkit and the
Kerosene contributors; its five license/notice files stay byte-identical. The
Indica Purple Haze theme adaptation is Copyright (C) 2026 the Indica
contributors, GPL-3.0-or-later, adapted from the prior Vodka Indica Kerosene
theme (`indica.ini`, SHA-256
`fcf3cecb9a65f63b12844d32b4714a475b1fe8e62d49232165e11c0f35de0762`); the Indica
leaf artwork (`indica-logo.png`, SHA-256
`e846a0eecc0078c395d2835f101261d319647d150cca4d8e55437a6abec12ba7`) is reused
unchanged as banner particles only. The stock KEROSENE logo, kerosene.gg site
label and version stay visible; no affiliation or endorsement by the Kerosene
authors is claimed. Delivery is copy-if-absent only and selection is manual in
Kerosene under Settings > Appearance > Theme > Indica Purple Haze; existing
user themes, settings and a legacy `indica.ini` are left untouched with no
automatic selection or silent normalization. See
[`INDICA_PURPLE_HAZE_CONTRACT.md`](INDICA_PURPLE_HAZE_CONTRACT.md),
[`indica-purple-haze.contract.json`](indica-purple-haze.contract.json) and
[`indica-purple-haze/indica-purple-haze-credits.txt`](indica-purple-haze/indica-purple-haze-credits.txt).

## Download-on-toggle entries (not bundled)

The 0.3.1 catalog metadata also lists two **download-on-toggle only** native
mods under `download_only` in `qol/manifest.json`; their bytes are never in
this installer, release payload or cache, and they are never mirrored or
redistributed:

- **Leonida Motels 0.8.0 by sjackp** - all rights reserved; download only from
  the official GitHub release; credit/link required; `Motels.dll` +
  `Motels.ini` sidecar in `%LOCALAPPDATA%\Indica\qol\native`.
- **Homestead 0.4.1 by svnvs** - personal play/share links only, no mirroring
  or passing on; download only from the official GTAHub release;
  `homestead.dll` + `Homestead\` folder (3,429 files, 55,833,948 B) beside it
  in `%LOCALAPPDATA%\Indica\qol\native`. `LICENSE.md` is not inside the ZIP;
  official licence link https://git.gtahub.st/seven/homestead/raw/tag/v0.4.1/LICENSE.md
  (1,925 B, SHA-256 `ffeb610186ee016b9ba82b255e193d295c5584ee3433f9e00f562b22c3fc4fdd`;
  Homestead is not MIT). Optional `Christmas-1.hsp` pack excluded; Indica does
  not seed or modify Homestead preferences.

**Garage Homestead Add-on 0.6** is parked/not offered and is not an approved
catalog entry. See [`DOWNLOAD_ONLY.md`](DOWNLOAD_ONLY.md) for official URLs,
pinned hashes, license constraints and UI/error requirements.

## Validation status

Hashes, archive structure, no-0.27.0 exclusions, layout, seed contents,
installer/payload inclusion, download-only catalog separation, source-theme pins,
manifest theme metadata, counts and fail-closed checks are covered by
`test_qol_payload.py`, `test_indica_purple_haze_contract.py` and
`qol_payload.py`. Real-cache and packaging tests derive an isolated temporary
cache from the read-only pinned raw archives and never write the shared 0.3.3
payload cache. No payload was executed, launched or installed while packaging.
Live compatibility of ViceHook 0.33.0 and its adapter, Fair Races 0.4.1,
Kerosene 0.14.1-alpha (including the Indica Purple Haze theme) and Spotify Radio
0.3.3 under Coroq 1.5.1 (Kerosene upstream ships 0.27.0), and of the
download-only Leonida Motels and Homestead add-ons, was not validated in a live
game session for 0.3.1 and remains a user-approved live test window. The
representative Indica Purple Haze preview is static/offscreen only, not live
in-game validation.
