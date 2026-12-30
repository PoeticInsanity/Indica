# Indica 0.3.1 QoL payloads (build tooling)

This folder pins and packages the four approved QoL add-ons and the signed
ViceHook/Kelvaroq adapter into the Indica 0.3.1 release tree:

| Component | Version | Default | Runtime files |
| --- | --- | --- | --- |
| ViceHook | 0.33.0 | ON | `live/ViceHook.dll`, `live/ViceHook.ini` seed |
| ViceHook Kelvaroq adapter | 0.33.0 loader | ON with ViceHook | `live/ViceHookKelvaroq.dll` |
| Fair Races | 0.4.1 | ON | `live/FairRaces.asi`, `live/FairRaces.ini` |
| Kerosene | 0.14.1-alpha | ON | `live/Kerosene.asi`, `live/Kerosene/**` (no updater/install scripts) |
| Spotify Radio | 0.3.3 | OFF (opt-in) | `live/vi_radio.asi`, `live/vi_radio.toml` seed |

All runtime files sit flat in `qol/live/` (with Kerosene's own data folder
`qol/live/Kerosene/`), exactly as `LOADER.md` requires; do not split plugins or
the adapter into separate folders. License and notice texts are in
`qol/licenses/`; `qol/manifest.json` is the pinned manifest.

## Pinned cache (outside the git repository)

Payload binaries are not committed. The external cache is resolved from
`--cache <dir>`, `INDICA_QOL_CACHE=<dir>`, or by default a sibling
`payload-cache\indica-0.3.1-qol` folder under the repository's parent or
grandparent directory:

```text
<qol-cache-dir>\
  raw\                           official archives + vendor checksum/license/readme files
  qol\                           verified extracted release-tree qol/ folder
  manifest.json                  copy of tools/indica-qol/qol-manifest.json
  retrieval.json                 fetch URLs, sizes, SHA-256 values and UTC timestamps
```

Use `INDICA_QOL_CACHE=<dir>` or `--cache <dir>` to override the cache location.
Build scripts never download; they fail closed if any pinned file is missing
or differs.

Initialize/refresh the cache (re-downloads pinned official URLs; never executes
anything; FairRaces has no official URL so pass its local zip):

```powershell
python tools/indica-qol/qol_payload.py fetch --fairraces-zip <path-to-FairRaces-0-4-1.zip>
python tools/indica-qol/qol_payload.py verify-cache
```

Without re-downloading, verify or rebuild the extracted `cache\qol` from
already pinned raw files:

```powershell
python tools/indica-qol/qol_payload.py verify-cache
python tools/indica-qol/qol_payload.py build-cache
python tools/indica-qol/qol_payload.py summary
```

## Release-tree recipe

1. Build the complete 0.3.1 portable package with
   `launcher/scripts/package_windows.py` (add `--qol-cache <dir>` if the cache
   is not at the default path). The portable zip includes `qol/`; packaging
   fails if the cache or pins are missing.
2. Unpack it with `launcher/scripts/release_tree.py tree --package <zip> --out
   <tree>`. Both `tree` and `list` verify `qol/` against the manifest and write
   `indica-files.json` including all `qol/` files (263 files: 262 + manifest in
   the 0.4.0 source manifest; the unchanged 0.3.3 release tree remains 259
   files: 258 + manifest). A tree without `qol/` is refused.
3. If a staging tree was assembled another way, stage the verified folder
   before generating the manifest:

   ```powershell
   python tools/indica-qol/qol_payload.py stage-tree --tree <tree>
   python tools/indica-qol/qol_payload.py verify-tree --tree <tree>
   ```

4. Build `IndicaSetup.exe` / `Indica-Setup-<version>.exe` via
   `launcher/installer/build_bundle.py` and `build_installer.py`. Both verify
   `qol/` before invoking ISCC; the Inno `[Files]` wildcard installs the whole
   tree, so the payload lands at `{app}\qol` (and is included in the
   uninstall/update manifest handling).
5. Build the update payload with `tools/indica-update/build-payload.py
   --parity-out <parity.json>`; it now requires and verifies `qol/`, includes
   every qol file in the zip, reports `groups.qol` and `qol.manifest_sha256`
   for the parity audit.

`qol_payload.py` also offers `verify-archive --archive <portable-or-payload.zip>`
for targeted checks.

## Runtime behavior in Indica 0.3.3

The bundled 0.3.1 payload files are unchanged. The manifest and download-only catalog now pin
Homestead 0.4.1 (still download-only, default OFF; not in `qol/` or the cache; optional
`Christmas-1.hsp` pack excluded; no Homestead preference seeding). For Indica 0.3.3, every QoL row
enforces OFF = NOT LOADED:

- Disabled live plugins (Fair Races, Kerosene, Spotify Radio including `.asi`, config and data) are parked outside
  `%LOCALAPPDATA%\Indica\qol\live` in `%LOCALAPPDATA%\Indica\qol\parked` and restored only when toggled ON;
  `%LOCALAPPDATA%\Indica\qol\live` contains only enabled plugin files.
- ViceHook and its adapter are exposed and loaded only when an enabled live plugin needs them.
- Seed copy-if-absent and the enabled-row repair and reconciliation pass at startup and refresh
  (Qol.ReconcileRowLive, Qol.SyncLive, QolStore.BuildSnapshot) handle only enabled rows and never re-seed or restore
  disabled plugin files into
  `qol\live`.
- Native mods (Leonida Motels, Homestead) and Discord presence run only when enabled, healthy and installed;
  download-on-toggle never downloads while OFF; `COROQ_QOL_MODS` and `COROQ_LOAD_DLLS` include only enabled entries.
- The 0.3.2 QoL store migrates on the next normal launch or refresh; safe or no-mods launches leave the store untouched.
  Damaged or missing parked files fail closed, and backups and health state are preserved.

## Indica Purple Haze theme (0.4.0 source payload; not in 0.3.3)

For Indica 0.4.0 the Indica Purple Haze Kerosene theme is pinned in the source
payload manifest and emitted by `qol_payload.py` from the source files under
[`indica-purple-haze/`](indica-purple-haze/). The contract is
[`INDICA_PURPLE_HAZE_CONTRACT.md`](INDICA_PURPLE_HAZE_CONTRACT.md) with
[`indica-purple-haze.contract.json`](indica-purple-haze.contract.json). The
source manifest now has 262 files / 27,759,037 bytes (249 live, 13 license;
263 release-tree files with the manifest). The four new payload paths are
`live/Kerosene/themes/indica-purple-haze.ini`,
`live/Kerosene/themes/indica-logo.png`,
`live/Kerosene/themes/indica-purple-haze-credits.txt` and
`licenses/Indica-Purple-Haze/CREDITS.txt`.

The theme reuses the prior Vodka Indica palette and leaf artwork as banner
particles while keeping the stock KEROSENE logo, kerosene.gg site label,
version, F4 settings seed and existing user themes intact. It is never selected
automatically: choose it manually in Kerosene under Settings > Appearance >
Theme > Indica Purple Haze. Files are delivered copy-if-absent only; existing
user theme copies, `settings.ini`, Workshop themes and a legacy `indica.ini`
are left byte-identical, with no silent normalization. **Not in the 0.3.3
payload, manifest or release tree; no live game/launcher validation is
claimed.** Existing tests derive an isolated temporary cache from the read-only
pinned raw archives; the shared 0.3.3 payload cache and release artifacts remain
untouched. Static/contract checks:
`python -m unittest discover -s tools/indica-qol -p "test_indica_purple_haze_contract.py" -v`.

## Manifest contract for the launcher

`qol/manifest.json` is byte-identical to `tools/indica-qol/qol-manifest.json`.
Fields the launcher should read:

- `tree_root` / `install_root`: `"qol"` (app-relative root; installed to
  `{app}\qol`, i.e. `install_path` `"{app}\qol"`).
- `live_root`: `"qol/live"`; the bundled seed source is `{app}\qol\live` and the launcher target is
  `%LOCALAPPDATA%\Indica\qol\live` (`launcher_seed.target`). In 0.3.3 Seed copy-if-absent and the enabled-row repair and reconciliation pass at startup and refresh handle
  only enabled rows; the runtime live folder contains only enabled plugin files, while disabled files are parked in
  `%LOCALAPPDATA%\Indica\qol\parked` and restored only when toggled ON.
- `launcher_seed.policy`: `"seed_if_absent_never_overwrite_user_files"`.
- `seed_files`: `live/ViceHook.ini`, `live/Kerosene/settings.ini`,
  `live/vi_radio.toml`; copy these only when the target does not exist and
  never overwrite a user-edited file. Effective defaults:
  - ViceHook: `console_key=none`, `reload_key=none`, `[updates] check=0`
  - Kerosene: `menu_key=F4` only; all other hotkey and pad bindings
    (`clean_*`, `ghost_*`, `noclip_*`, `first_person_*`, `waypoint_*`,
    `undo_teleport_*`, `auto_drive_*`, `vehicle_jump_*`, `restore_character_*`,
    `spooner_*`, `search_*`, `favorites_*`, `favorite_row_*`, `menu_pad`,
    `reload_plugins_pad`) are `none`; `update_check=0`, `workshop_consent=0`,
    `workshop_enabled=0`, `workshop_check_start=0`, `workshop_auto_themes=0`.
  - Spotify Radio: `auto_update = false`, `auto_update_rc = false`,
    `controller_skip = false`, `album_art = true`
- `defaults`: `fair_races: true`, `kerosene: true`, `spotify_radio: false`,
  `discord_presence: true` (Discord presence is launcher-owned; no payload
  file is needed).
- `components`: ids `vicehook`, `vicehook_loader`, `fairraces`, `kerosene`,
  `spotify_radio`, with version/license/notice metadata and license file paths.
- `files`: every runtime/license file under `qol/` except `manifest.json` (262
  in the 0.4.0 source manifest), each with size and SHA-256; the release
  manifest `indica-files.json` additionally hashes `qol/manifest.json` itself.
  Bundled `Kerosene/` files, including the three Indica Purple Haze theme files,
  are copied copy-if-absent from `qol/live/Kerosene/`; existing user copies win.
- `indica_theme`: metadata for the Indica Purple Haze theme (GPL-3.0-or-later,
  author `Indica contributors`, `Vice Violet` base, `kerosene_compatibility`
  `0.14.1-alpha`, manual selection path, `auto_selected: false`,
  `overwrites_user_files: false`, `seed_policy: copy_if_absent`, four pinned
  files, and a notice crediting Kerosene without claiming affiliation).
  `qol_payload.py` hard-pins the four payload paths and source file hashes.
- `excluded`: explicit list of old ViceHook 0.27.0 files, SDL3, updater/install
  scripts and other vendor material that must never be bundled. `qol_payload.py`
  also hard-codes those hashes and refuses them anywhere in `qol/`.
- `native_store`: lock for the separate native download-only store
  `%LOCALAPPDATA%\Indica\qol\native` (not shipped in `qol/`; `qol\live` stays
  the five bundled components). Option (a) is implemented in 0.3.1: the
  launcher owns the store and its System page QoL rows (launcher-only; not
  the in-game F10 overlay), and engine `mods.rs` loads native QoL mods from that
  hidden store through `COROQ_QOL_MODS`.
- `download_only`: text-only catalog for **Leonida Motels 0.8.0** and
  **Homestead 0.4.1** (default OFF, official asset URL + size + SHA-256,
  licensing/credit/notices, native store layout, UI/offline/error notes;
  `LICENSE.md` link not inside the ZIP; optional `Christmas-1.hsp` pack excluded;
  no Homestead preference seeding). Never bundled, cached or mirrored. See
  [`DOWNLOAD_ONLY.md`](DOWNLOAD_ONLY.md).
- `parked_addons`: **Garage Homestead Add-on 0.6** parked/not offered/not
  approved; never bundle/catalog as an approved download entry.

## Exclusions and safety checks

- Kerosene's `mods/ViceHook.dll` 0.27.0, `bin/xinput1_4.dll` 0.27.0,
  `sdl3/SDL3.dll`, `mods/Kerosene/update.*` and `mods/Kerosene/updater/*` are
  never extracted into `qol/`.
- No `.bat/.cmd/.ps1/.sh/.exe/.lnk` or unusual DLL/ASI may appear under
  `qol/live/`; only the five known live binaries are allowed.
- Any path traversal, case-duplicate, symlink, extra/missing file, hash/size
  mismatch, tampered source theme file or tampered manifest fails closed.
- The Indica Purple Haze source files are pinned by size and SHA-256 in
  `qol_payload.py` and the manifest; no theme adds a script, executable, sound,
  font or changed upstream Kerosene file.
- Tests: `python -m unittest discover -s tools/indica-qol -p "test_*.py" -v`.
  The real-cache and packaging tests build an isolated temporary cache from the
  read-only pinned `raw/` archives and never write the stable 0.3.3 cache;
  synthetic tests always run and cover refusal paths without network or payload
  execution.
