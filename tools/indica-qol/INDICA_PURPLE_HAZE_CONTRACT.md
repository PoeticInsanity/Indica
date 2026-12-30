# Indica Purple Haze — Kerosene theme contract (0.4.0)

**Status:** Implemented for Indica 0.4.0.
The theme is pinned in the 0.4.0 source payload/tooling/manifest and is delivered
copy-if-absent into the hidden Kerosene themes folder. **Indica 0.3.3, its shared
payload cache, installer, release tree and public artifacts are unchanged.** No
DLL, launcher, engine, PGO, feed or site changes were made.

Machine-readable contract: [`indica-purple-haze.contract.json`](indica-purple-haze.contract.json).
Theme source files: [`indica-purple-haze/`](indica-purple-haze/).
Static checks: [`test_indica_purple_haze_contract.py`](test_indica_purple_haze_contract.py).

## 1. Prior originals — read-only verification

Only two allowed entries were read from the prior published release archive; the
other 493 entries were not read, extracted or copied. No user settings or state
were copied.

- Archive: prior Indica v0.1.2 release archive (read-only), 452,146,908 bytes, 495
  entries (495 unique names); only the two entries below were read.
- `mods/Kerosene/themes/indica.ini`
  - 1,970 bytes, SHA-256
    `fcf3cecb9a65f63b12844d32b4714a475b1fe8e62d49232165e11c0f35de0762`
    (expected prefix `fcf3cecb9a65`; matches).
  - Observed old behavior: `name = Indica Purple Haze`, `base = Vice Violet`,
    `requires_kerosene = 0.13.5`, `logo_image = indica-logo.png`,
    `logo_scale = 1.0`, `show_site = 0`, `show_version = 0`, palette accents
    `#B45CFF` / `#7CF27A` with dark purple banner, glass menu and violet glow.
- `mods/Kerosene/themes/indica-logo.png` → reused unchanged
  - 56,998 bytes, SHA-256
    `e846a0eecc0078c395d2835f101261d319647d150cca4d8e55437a6abec12ba7`
    (expected prefix `e846a0eecc00`; matches).
  - PNG signature `89504e470d0a1a0a`, 256×256, 8-bit RGBA; purple Indica leaf
    with green veins on a dark rounded tile.

The old theme replaced the Kerosene banner logo with the Indica icon and hid
the Kerosene site/version labels. Those three choices are intentionally **not**
carried forward.

## 2. Packaged native theme support and licensing inventory

The 0.4.0 source manifest now pins **262 files / 27,759,037 bytes** (249 live,
13 license/notice files; 263 release-tree files including the manifest), 77,804
bytes, SHA-256
`4833565b93f8138542e62e7ea50ce98bef6038a7af5ab0d11337dfdb0dc0faa9`.
The prior 0.3.3 baseline (258 files / 27,695,222 bytes; 246 live, 12 license;
259 tree files; manifest 76,051 bytes SHA-256
`943d1e732d6b0e1dec05a354a1c8189e0c3281dc2a4053681de28c0833147c7a`) and its
shared external pinned cache are unchanged. Tests build an isolated derived
cache in temporary storage from read-only raw archives.

### Kerosene component and native theme assets

| Asset | Bytes | SHA-256 |
| --- | ---: | --- |
| `live/Kerosene.asi` (0.14.1-alpha, MIT) | 7,918,080 | `9c786545d6342fbc806b66e545f13c6aee26d98b61270a4c347f7d7d977e6e1c` |
| `live/Kerosene/settings.ini` (seed) | 844 | `4f2f8ea00e825fcee29ebd3dfb413f6e27745db1d17a210174d41e6aa4858e82` |
| `live/Kerosene/themes/README.txt` | 22,205 | `64608e507296917a33f20d1a3dbea2f188ef2343446c58890061be1607780137` |
| `live/Kerosene/themes/keys.json` | 4,971 | `6f3a568758b2cba909f825ceae981cec529e1d093e0a011721a54befe56255b2` |
| `live/Kerosene/themes/midnight_gold.ini` | 935 | `dd6d75a6be96ebed0d2d625dcf317953cff91fea2f9f81e714ff61accc336747` |
| `live/Kerosene/themes/neon_glass.ini` | 1,582 | `72b9c68fd71e4ce759b128b98268cc0ff6faa85798e745f41bfff4552e69e7a3` |
| `live/Kerosene/themes/indica-purple-haze.ini` | 2,753 | `5365cc4379a1a0e798683ff2ee6572dc2a9401521ace6ad2a554ebafce21c609` |
| `live/Kerosene/themes/indica-logo.png` | 56,998 | `e846a0eecc0078c395d2835f101261d319647d150cca4d8e55437a6abec12ba7` |
| `live/Kerosene/themes/indica-purple-haze-credits.txt` | 2,032 | `bd16b4f9eac739167caa44656e182ffa1830439d8b5ec050bc3c4f72a9efe076` |
| `licenses/Indica-Purple-Haze/CREDITS.txt` | 2,032 | `bd16b4f9eac739167caa44656e182ffa1830439d8b5ec050bc3c4f72a9efe076` |

License/notice files shipped unchanged under `qol/licenses/Kerosene/`:

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `Kerosene-LICENSE.txt` | 1,155 | `b02fe5bfe7a3d44c52223b68621d5455e01a3e0e5694893b59c42a4f1e9ecd18` |
| `SDL3-LICENSE.txt` | 884 | `1c040b8271b37e5076359f8fd54240e371114112924d2df81ef87c7d6a1dfdfd` |
| `THIRD-PARTY.txt` | 23,188 | `7ee8a9b67feb4c2ebcaf5d6a7fce30eac59b770bf822084055d8b021644c1981` |
| `ViceHook-LICENSE.txt` | 1,070 | `60427ca4ff6796cbc6cb620ceeca02187f6f4e9db3e92bda7119c59fe9a84201` |
| `ViceHook-NOTICE.md` | 15,829 | `9abe4bd8b4924e838dd43582a05581760c42d617ac3e5cdd3250afa29f646f8c` |

Kerosene is MIT, Copyright (c) 2026 ACDevkit and the Kerosene contributors
(https://github.com/ACDevkit/Kerosene, https://kerosene.gg, release tag
v0.14.1-alpha). `qol_payload.py` pins the four new theme paths in code and
validates the manifest's `indica_theme` metadata; upstream files stay byte-identical.

### Native theme behavior (from pinned upstream README.txt / keys.json)

- Kerosene natively reads `Kerosene/themes/*.ini` (or a subfolder with
  `theme.ini`). New files are found when the menu opens or via
  `Settings > Appearance > Reload Themes`; saving a selected theme's file
  applies within a second. Themes are chosen manually under
  `Settings > Appearance > Theme`, beneath the built-in themes.
- Every key is optional; `base` names a built-in theme (Vice Violet, Neon Pink,
  Ocean Cyan, Sunset Drive, Miami Mint, Christmas). Unknown/unreadable keys are
  logged to `ViceHook.log`; Indica does not rewrite theme files.
- `logo_image` replaces the Kerosene logo in the banner (`logo_scale` sizes
  it). `show_site = 1` shows `kerosene.gg` in the banner; `show_version = 1`
  shows the version there. The defaults are 1; the old Indica theme explicitly
  hid both and replaced the logo.
- `particles` selects `none`, snow, rain, sparks, bubbles, stars, confetti or
  `image` (`particle_image`); `particle_area` is `banner`, `menu` or `screen`.
  Pictures, fonts and sounds referenced by a theme live in that theme's folder.
- Kerosene settings: `Kerosene/settings.ini` is a copy-if-absent seed only
  (`menu_key=F4`, all other hotkeys/pads `none`, `update_check=0`,
  `workshop_consent=0`, `workshop_enabled=0`, `workshop_check_start=0`,
  `workshop_auto_themes=0`). Existing settings are never overwritten.
- Existing user themes and Workshop themes live under the user's
  `Kerosene/themes`/`Kerosene/workshop/themes`; disabled Kerosene files are
  parked outside `qol\live` and restored on re-enable.

### Implemented payload/pipeline behavior

- `qol_payload.py` copies every non-excluded `mods/Kerosene/**` file from the
  pinned upstream LARP archive to `qol/live/Kerosene/**` and emits the three
  Indica theme files from `tools/indica-qol/indica-purple-haze/` to
  `live/Kerosene/themes/`; the credits file is also emitted to
  `licenses/Indica-Purple-Haze/CREDITS.txt`. Source bytes are checked against
  hard-coded pins before writing. The manifest pins all four paths and carries
  product-facing `indica_theme` metadata.
- Launcher `Qol.ReconcileRowLive` seeds every file under the bundled
  `Kerosene/` folder copy-if-absent (`File.Exists` wins) and parks/restores
  disabled Kerosene files. It never selects a theme or edits `settings.ini`, so
  no launcher code change is required; existing user themes/settings win.
- `tools/indica-qol/README.md`, `THIRD_PARTY_NOTICES.md`,
  `launcher/THIRD_PARTY.md` and `tools/indica-update/README.md` document the
  theme files, counts, credits and copy-if-absent behavior.

## 3. Indica Purple Haze design

Theme source files under `tools/indica-qol/indica-purple-haze/`:

| File | Bytes | SHA-256 | Role |
| --- | ---: | --- | --- |
| `indica-purple-haze.ini` | 2,753 | `5365cc4379a1a0e798683ff2ee6572dc2a9401521ace6ad2a554ebafce21c609` | Adapted theme |
| `indica-logo.png` | 56,998 | `e846a0eecc0078c395d2835f101261d319647d150cca4d8e55437a6abec12ba7` | Reused prior artwork |
| `indica-purple-haze-credits.txt` | 2,032 | `bd16b4f9eac739167caa44656e182ffa1830439d8b5ec050bc3c4f72a9efe076` | Credits/usage notice |

Design decisions (enforced by static tests):

- **Reuse palette and structure** from the prior Vodka Indica theme: accents
  `#B45CFF` / `#7CF27A`, dark purple banner `#241434` → `#110918`, glass menu,
  violet edge/glow, selection and footer palette; `name = Indica Purple Haze`,
  `base = Vice Violet`, `requires_kerosene = 0.13.5` (works with bundled
  0.14.1-alpha).
- **Keep KEROSENE branding prominent:** do *not* set `logo_image`; the stock
  KEROSENE banner logo and menu identity stay. Explicitly keep
  `show_site = 1` (`kerosene.gg`) and `show_version = 1` in the banner.
- **Reuse prior artwork without replacing the logo:** `indica-logo.png` is
  unchanged byte-for-byte and used only as small banner particles
  (`particles = image`, `particle_image = indica-logo.png`,
  `particle_area = banner`, `particle_count = 16`, `particle_speed = 0.45`,
  `particle_size = 20`, `particle_direction = auto`, `animation_fps = 20`).
- **Keep settings and F4:** no theme hotkey, network or settings keys; the
  bundled `Kerosene/settings.ini` seed (844 B) is unchanged with F4 as the only
  hotkey. Theme selection is manual (`Settings > Appearance > Theme > Indica
  Purple Haze`), never automatic. No user `settings.ini` or theme state is
  written.

### Preservation and normalization rules

1. **No normalization by default.** Existing user themes, `themes/README.txt`,
   `keys.json`, `midnight_gold.ini`, `neon_glass.ini`, Workshop themes,
   `settings.ini` and any legacy `indica.ini` stay byte-identical. Unknown,
   modified or malformed user files are never silently repaired or rewritten.
2. **Copy-if-absent only.** Bundled theme files are copied only when the target
   path is absent; an existing user file wins. Disabling Kerosene parks/restores
   files without deleting or rewriting user themes.
3. **Legacy recognition is explicit and copy-only.** Only the exact prior hash
   `fcf3cecb9a65f63b12844d32b4714a475b1fe8e62d49232165e11c0f35de0762` may be
   recognized as the legacy Indica theme. Any future migration must be
   user-initiated copy-on-write to a new path with backup; the original is
   never edited in place and no theme is auto-selected.
4. **No auto-activation / no preference writes.** Indica does not select or
   modify a Kerosene theme or any setting.

### Compatibility and safety

- All keys in the theme are documented Kerosene 0.14.1-alpha theme keys (or
  style-engine `part_property` keys documented in the pinned README.txt); no
  unknown or custom keys and no `import`/variables/fonts/sounds.
- Forbidden in this theme: `logo_image`, `logo_visible`, `logo_alpha`,
  `logo_scale`, hotkey/update/workshop keys, sound/font keys. Any future edit
  that adds one must stop at the static test.
- Only text `.ini`, PNG artwork and `.txt` credits; no scripts, executables,
  path traversal or changed upstream Kerosene files. No live game/launcher
  validation is claimed.

### Licensing and credits

- All five Kerosene license/notice files are preserved unchanged (MIT,
  copyright ACDevkit and Kerosene contributors).
- `indica-purple-haze-credits.txt` (also shipped as
  `licenses/Indica-Purple-Haze/CREDITS.txt`) credits Kerosene and its authors,
  states MIT and official links, credits Indica contributors and the prior
  Vodka Indica theme/artwork with hashes, notes the theme files are part of
  Indica under GPL-3.0-or-later, and states no affiliation/endorsement by
  Kerosene.
- Do not remove Kerosene credits/logo or imply Kerosene authors endorse Indica.

## 4. Docs/payload coverage and verification

### Implemented in this slice

- `tools/indica-qol/qol-manifest.json` pins the four new files and
  `indica_theme` metadata; counts are 262 files / 27,759,037 bytes (249 live,
  13 license; 263 with manifest). All upstream Kerosene files and seeds remain
  byte-identical.
- `tools/indica-qol/qol_payload.py` copies the theme sources with source-pin
  checks and validates manifest `indica_theme` metadata and pins.
- Existing launcher seed/health logic delivers the theme copy-if-absent with no
  C#/DLL/engine change; F4 and user files are preserved.
- Docs: `README.md`, `THIRD_PARTY_NOTICES.md`, `launcher/THIRD_PARTY.md`,
  `tools/indica-update/README.md` and this contract.
- Tests: `test_indica_purple_haze_contract.py` (contract/source/manifest
  checks) and updated `test_qol_payload.py` / `test_build_tools.py` derive an
  isolated temporary cache from read-only raw archives to verify cache,
  staging, packaging and payload counts without touching the stable 0.3.3
  cache.

### Runtime release docs (later release work)

- Update `launcher/RELEASE_NOTES.md`, `CHANGELOG.md` and `docs/releases.md` for
  0.4.0 when a 0.4.0 release is built; sync `bin/` mirrors if launcher docs
  change. Do not rewrite historical 0.3.3 notes.

### Representative preview artifact

A static/offscreen representative preview was generated as a build preview
artifact (not committed to the worktree or shipped):

- `indica-purple-haze-preview.png`: 1280×720 PNG, 96,062 bytes, SHA-256
  `2dc97b5345d03345fd339cd25b34e115a689036cd183d15375f9a4163576e6d3`.
  It is clearly labeled "representative preview only; not live in-game
  validation" and uses the pinned Indica Purple Haze palette and
  `indica-logo.png` particles in a mock menu.
- `indica-purple-haze-preview.json`: 2,231 bytes, SHA-256
  `f94be0777e199db51ad7d62a700431f9d08eb6fc9f57c4e4c20f024610e0f416`,
  recording the label, source hashes, displayed values and limitations. It is
  not live game/launcher validation.
