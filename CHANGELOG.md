# Changelog

All notable changes to Indica are documented in this file.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/), and Indica follows
[Semantic Versioning](https://semver.org/). The player-facing notes of each release are in
[`launcher/RELEASE_NOTES.md`](launcher/RELEASE_NOTES.md).

## [0.3.3] - 2026-12-26

Stable release on the complete Coroq 1.5.1 base, released 26 December 2026, following 0.3.2 (which remains available and is
superseded by 0.3.3); 0.3.1 remains available and is superseded, and 0.3.0 remains the previous stable release. Indica 0.3.3 is
the current public stable release, published on GitHub Releases, mirrored on GTAHub and offered through the signed stable
update feed. Release title is `Indica 0.3.3` only. It contains the leaf/controls/sidebar follow-up, Homestead 0.4.1 as a
download-on-toggle catalog entry (default OFF, never bundled) and a **fresh-profile PGO engine**. The fresh captured
profile `engine/pgo/coroq.profdata` (17,813,536 bytes, SHA-256
`1ec5af7148154a369948b2273bdd39bc6eb96987ce54aee656f25573dd863f04`, 47,042 functions, 9,512 ran, `error_count=0`) passed
the strict gate: 0 functions without profile data, 0 mismatches, `COROQ_PGO_MAX_FUNCTION_KB=1280` override, freshness passed,
size guard passed, exit 0. Earlier 0.3.3 PGO records for the frozen T1905 upload-ready 0.3.3 candidate are that frozen
candidate's history/evidence, not this release. No live gameplay, installer or update-feed validation is claimed.

### Changed

- Control presets simplified to a stock **Key layout** slider: the separate launcher Settings > Controls page
  and redundant Control preset row are removed. The top **Game settings > Controls > Key layout** slider now has
  two segments in all nine languages, **Indica** (default) and **Modern**, in the launcher and F10. **Indica** is the
  stock Coroq 1.5.1 **Action game** layout with only these shared and per-context changes: `[keys] Walk = "LAlt"`,
  `DpadDown = "Down, Z"`, `LS = "LShift, CapsLock"`, `RS = "C, CapsLock"`, `[on_foot] walk_scale = 0.4`,
  `[keys.vehicle] RB = "Mouse1, Q"`, `[keys.boat] RB = "Mouse1, Q"` and `[mouse] enabled = true`. **Modern** uses
  the unmodified stock Action game defaults. Choosing either applies at once; Custom appears when the overlay
  matches neither. There is no Sprint helper, no `sprint_mode` write, no A, X or B overrides and no other change.
  A new installation uses the Indica layout without writing an overlay; existing users' overlays are not silently
  rewritten. Saved keybind profile data, backups/customizations and stock per-game/F10 editing remain; the per-device profile UI is not shown in this follow-up.
- Settings sidebar cleanup: removed only the bottom **Ultrawide** and **Ultrawide Max** shortcuts; presets, display
  controls, Guide and Reset remain.
- Animated shader leaf: the launcher rail replaces the missing flame glyph with the Indica leaf, showing cold (needs
  preparation), real-progress thawing (blue to purple to amber gentle pulse, or a gentle pulse when no real percent
  exists), paused/stopped frozen, and ready fiery orange/red tips. Tooltips and accessibility are localized and use
  real shader states with no invented percentages; reduced motion is respected.
- First-run graphics preset picker offers Indica's curated six presets: Series S, Series X, PS5 Pro, Ultra, Ultrawide
  and Ultrawide Max, matching Game settings and F10; skipping keeps Ultra for this PC.
- Homestead 0.4.1 download-on-toggle QoL catalog pin (default OFF, never bundled or mirrored): official GTAHub v0.4.1 asset
  `Homestead-0.4.1.zip` 95,700,570 bytes, SHA-256 `42a37d1b0aec6cae58681b01769cc501409c94f744cea33852c53e9142cac23d`;
  `homestead.dll` 39,335,424 bytes, SHA-256 `b5181b7a6acae0cbd8afed1ababd906c3ca4740442bf0e24900da1f988a0d1be`;
  `Homestead\` data folder 3,429 files / 55,833,948 bytes (extracted total 3,430 files / 95,169,372 bytes, ~90.8 MiB;
  archive ~91.3 MiB; UI ~91 MB). Non-MIT Homestead licence (personal play and sharing links only; `LICENSE.md` 1,925 bytes
  from repo tag v0.4.1 is not inside the ZIP) with download-only notice; preserve `CREDITS.md`, `THIRD-PARTY.txt` and
  `README.md`; do not modify the DLL and do not use the `Homestead.exe` installer/updater path. The optional
  `Christmas-1.hsp` pack is excluded and never pinned, bundled or downloaded.
- Homestead 0.4.1 preference seeding is not implemented: the exact supported configuration format/token for new preferences
  (controller shortcut Off) is unverified, so Indica does not seed or edit `homestead-settings.tsv` or any Homestead
  preferences. Users can set **Settings > General > Controller shortcut > Off** manually to avoid the L3 + R3 (LS + RS)
  conflict with Indica's Caps Lock LS + RS chord; existing preferences, records, layouts, saves and disabled states remain
  untouched and are never overwritten.

### Fixed

- Enforced QoL OFF = NOT LOADED for every QoL mod: disabled live plugins (Fair Races, Kerosene, Spotify Radio including
  `.asi`, config and data) are parked outside `qol\live` in `%LOCALAPPDATA%\Indica\qol\parked` and restored only when
  toggled ON, so `qol\live` contains only enabled plugin files. ViceHook and its adapter are exposed and loaded only when
  an enabled live plugin needs them. Seed copy-if-absent and the enabled-row repair and reconciliation pass at startup
  and refresh handle only enabled rows and never re-seed or restore disabled plugin files into `qol\live`. Native mods
  (Leonida Motels, Homestead) and Discord presence run only when enabled, healthy and installed; download-on-toggle
  never downloads while OFF; `COROQ_QOL_MODS` and `COROQ_LOAD_DLLS` include only enabled entries. The 0.3.2 QoL store
  migrates on the next normal launch or refresh; safe or no-mods launches leave the store untouched. Damaged or missing
  parked files fail closed, and backups and health state are preserved.
- Launcher taskbar identity regression (present in 0.3.2): on 0.3.2 the running launcher's taskbar button took the
  Grand Theft Auto VI game shortcut identity and icon because Windows associated `coroq-desktop.exe` with the game
  shortcut (the only shortcut targeting `coroq-desktop.exe` was the game shortcut with the VI icon). In 0.3.3
  `coroq-desktop.exe` sets an explicit taskbar AppUserModelID (`PoeticInsanity.Indica.Launcher`) so its taskbar button
  and window show the Indica title and leaf icon, not the game shortcut identity. The GTA VI icon remains on the actual
  game window (`coroq-engine.exe` executable and window resource) and on GTA VI game shortcuts: desktop, Start menu and
  Steam shortcuts, embedded `game.ico` and the shortcut icon cache (`%APPDATA%\Indica\shortcuts`); existing installed
  game shortcuts and the cache keep the GTA VI game icon on update or launch. Only the Indica launcher's own identity
  stays the Indica leaf: `Indica.exe`, `coroq-desktop.exe` executable, window, tray and taskbar button, launcher
  shortcuts, `coroq-cli.exe`, `coroq-nvprofile.exe`, setup and uninstaller; no GTA VI icon is used for the launcher
  executable, executable icon, window, tray, taskbar button or launcher shortcuts, while the embedded `game.ico`
  remains only as the source for GTA VI game shortcut icons. Current 0.3.2 installs keep the old taskbar behavior; the
  fix lands in 0.3.3.

### Retained and release engineering

- Retains the complete 0.3.2 base on Coroq 1.5.1, including the curated six graphics presets, the QoL payload set, all
  nine approved QoL items, and the documented 0.3.2 Option A PGO record as history.
- Stable release: published on GitHub Releases, mirrored on GTAHub and offered through the signed stable update feed
  (`indica-update-stable`); Indica 0.3.3 is the current public stable release and Indica 0.3.2 remains available and is
  superseded by 0.3.3. Release version/title is `Indica 0.3.3` only; no live gameplay, installer or update-feed validation
  is claimed.
- Fresh-profile PGO release: captured profile `engine/pgo/coroq.profdata`, 17,813,536 bytes, SHA-256
  `1ec5af7148154a369948b2273bdd39bc6eb96987ce54aee656f25573dd863f04` (two fresh routes recorded 9,417 and 8,513
  functions; 47,042 functions in coverage, 9,512 ran, `error_count=0`); strict gate passed with 0 functions without
  profile data, 0 mismatches, documented `COROQ_PGO_MAX_FUNCTION_KB=1280` override, freshness and size guards passed, exit
  0. Optimized `coroq-engine.exe` 50,143,232 bytes, SHA-256
  `8d035a4fec229a36f703ef191d9e441eda50fa32785007711bdbdd60df8f06e3` (47.8 MiB, `.text` 32.58 MiB, 84,024 unwind
  entries, largest function 634.4 KiB); `coroq-watch.exe` 233,984 bytes, SHA-256
  `c46d8cfad89eb98ce571afb5449d31f512489e58396750850ba93fe51a8c9e41`; `PGO-REPORT.txt` 1,042 bytes, SHA-256
  `b0842e8f9e4d5467ba4a10f0e2dedaf323f1398e41834b91b1754912a6936d90`. The frozen T1905 upload-ready 0.3.3 candidate PGO
  record (profile reuse, old profile, engine/watch/report hashes) remains historical evidence in
  `docs/releases.md#pgo-evaluation-033`, not this release.
- Verification for this release: Homestead suites passed 10/10 (133.15s) and QoL payload tests passed 14/14; new
  launcher binaries `coroq-desktop.exe` 12,813,824 bytes, SHA-256
  `0f0db08e0c991bf45b953096fe070d7b6a9226b6ac9b20b6a1bd14cde7ef6fae` and `coroq-nvprofile.exe` 131,584 bytes, SHA-256
  `ded9fbe741950c2fa123c402dd7741f784231c9c90caceaf72c51fe019b577bf`.

## [0.3.2] - 2026-12-25

Hotfix release on the complete Coroq 1.5.1 base that supersedes 0.3.1, which was live briefly. It keeps the complete
0.3.1 feature set and fixes the Keybind editor so presets and edits reach the selected game; the Control preset is
simplified to Indica Classic only. Release title is `Indica 0.3.2` only.

### Fixed

- Keybind editor overlay path: the editor now reads and writes the selected game's controls overlay at
  `games\<hash>\overlay.toml` (inside that game's own settings folder), so presets and edits reach the game; the root
  `overlay.toml` is used only when no game is selected.
- Control preset simplified to Indica Classic only: it uses Coroq's stock Action game bindings (Space and Enter jump
  and confirm, R is X, LShift is the stock LS binding) with `DpadDown = "Down, Z"` added: Z is a second D-pad Down
  key for the map and character wheel while the stock Down arrow remains (GTA V muscle memory). Its only other
  additions are Walk on Left Alt and 40% walk speed (`on_foot.walk_scale = 0.4`). It writes no custom A, X, LS or B
  overrides, no `[keys] Sprint` binding and no `on_foot.sprint_mode` change. Information only, no binding added: Red
  Dead Redemption 2 Dead Eye is **Caps Lock** on PC (**L3 + R3** while aiming on a controller); Indica does not add
  Caps Lock or slow motion to the preset.
- Control preset selector: the Control preset row is the original Coroq-style segmented pill slider with the single
  stop Indica Classic. Choosing the stop applies it immediately, the row shows Custom when the overlay does not match,
  and the Current layout hint remains. My Keybinds apply and save remain separate action rows, not another slider
  stop; the old separate Apply buttons are gone.

### Retained and release engineering

- Keeps the 0.3.1 base and features: Kerosene F4-only seed (all other hotkeys and pad bindings off; updates, Workshop
  and network off), visible Settings > Safety UI (Safe launch toggle, Stock graphics repair/restore backups),
  six-preset lineup Series S, Series X, PS5 Pro, Ultra, Ultrawide, Ultrawide Max, QoL Improvements group (six rows),
  hidden add-on manager, Discord presence, optional download-on-toggle Leonida Motels and Homestead default OFF, all
  nine approved QoL items, and the documented PGO 1280 KiB override.
- Driving keys while at the wheel: G is the game's native horn key and H is the headlights key; on a controller,
  left-stick click is the horn and B is the lights. Indica Classic keeps the stock Action game binding with LS on
  LShift, so Left Shift also sounds the horn while driving; no extra binding is added beyond the game's native wheel
  controls.
- 0.3.2 reuses the unchanged 0.3.1 profile (17,768,608 bytes, SHA-256
  `64d1e3eff139d6fa2dea35e678e95555cd50b4d91c2464f99b6a43e2d3c38ba8`; recorded on frozen engine code `13e12842`)
  with no recapture. Under Option A, engine workspace and crate package metadata stay `0.3.1` solely for PGO profile
  symbol compatibility (`engine/Cargo.toml` and `engine/Cargo.lock` byte-identical to the 0.3.1 baseline), while the
  engine's user-visible display and version resource are `0.3.2` (PE resource `0.3.2`); the launcher, CLI, installer
  and setup are `0.3.2`. The existing-profile rebuild passed the gate (`COROQ_PGO_MAX_MISSING=0`,
  `COROQ_PGO_MAX_MISMATCH=0`, `COROQ_PGO_MAX_FUNCTION_KB=1280` after the original default-1024 KiB refusal at
  1066.2 KiB): 0 functions without profile data (limit 0), 0 mismatched (limit 0), freshness gate passed, `.text`
  31.06 MiB -> 31.06 MiB (+0.0%) against the previous 0.3.1 engine, largest function 1066.2 KiB and size guard passed;
  build exit 0. Shipped 0.3.2 binaries are new hashes: `coroq-engine.exe` 48,416,256 bytes, SHA-256
  `7c6429ce0bcda856b497e7e8a8509b6fc4995c06486cbe449d4d91fbcf5af01c`; `coroq-watch.exe` 233,984 bytes, SHA-256
  `33c34d8049e19024b0784c352a9d0fea7d48b21dc39bbbc777c9f52445994e58`; `PGO-REPORT.txt` 1,143 bytes, SHA-256
  `9d002815411fae2e69025bf2a7fae4e690aad7e23259ceebd87230c52ca08f0e`. The complete 0.3.1 PGO record remains in
  `docs/releases.md`.
- Active version 0.3.2 across launcher, CLI, MCP, installer, setup, user-visible engine display and version resource
  and docs (`0.3.2.0` Windows file version), while engine workspace and crate package metadata stay `0.3.1` solely for
  PGO profile symbol compatibility (`engine/Cargo.toml` and `engine/Cargo.lock` byte-identical to the 0.3.1 baseline).
  Release title is `Indica 0.3.2` only and scope details in the release body; descriptions of 0.3.1 and 0.3.0 remain as
  history.

## [0.3.1] - 2026-12-25

Stable release based on the complete Coroq 1.5.1 engine and launcher, adding the QoL add-on layer, Discord
presence, headless `--play`, the curated six-preset lineup with PS5 Pro and preset history, Shader Prep, Quick Play,
settings backup and rollback, a dedicated Keybind editor, visible Safe launch and Stock graphics repair/restore UI, and
the performance and ultrawide overview panels.

### Added

- QoL Improvements fold on the launcher's per-game Settings > System page above DLC and add-ons (launcher-only;
  not in the in-game F10 overlay), with six rows (Fair Races, Kerosene, Spotify Radio, Discord presence, Leonida
  Motels, Homestead) in all nine languages, backed by a hidden add-on manager whose files never appear in Mods.
  Bundled offline components: ViceHook 0.33.0, ViceHook Kelvaroq adapter 0.33.0, Fair Races 0.4.1, Kerosene
  0.14.1-alpha and opt-in Spotify Radio 0.3.3, with upstream notices under `qol/licenses/`. Kerosene's seed keeps
  only the F4 menu key, turns every other hotkey and pad binding off, and disables updates, Workshop and network
  access by default.
- Optional download-on-toggle native QoL entries for Leonida Motels 0.8.0 and Homestead 0.4.0 (default OFF, never
  bundled; exact official release assets with pinned archive size, SHA-256 and runtime pins, extracted to the hidden
  native store after archive-safety checks and installed atomically). Garage Homestead Add-on 0.6 is parked and not
  offered.
- Launcher-owned Discord presence, default ON for new installs with the built-in official Grand Theft Auto VI app ID
  (`1445160676522856458`), minimal `In game` status plus session timer, optional valid custom app ID override and
  migration that preserves the previous privacy choice.
- Headless `--play` without a launcher window or tray, with shared launch preparation, saves, restart handling, exit
  code propagation and Discord presence hooks; desktop, Start menu and Steam game shortcuts use the published
  76,630-byte GTA VI icon while launcher/setup/uninstall keep the Indica leaf.
- Curated six-preset lineup in order: Series S, Series X, PS5 Pro, Ultra (default for new games, corrected defaults),
  Ultrawide and Ultrawide Max. PS5 Pro is the upstream Coroq 1.5.1-style native 1440p preset with DLAA, fixed 2x frame
  generation, 30 FPS cap and Series X console profile; it applies no display override (native 16:9) and remains
  distinct from the 32:9 Ultrawide preset. Persistent preset history with Undo across restarts, hardware notes on saved
  presets and a one-click Ultrawide action with non-32:9 warning are included.
- Shader Prep page, Quick Play (Continue last save / New game with an isolated profile under `%LOCALAPPDATA%\Indica\quickplay`),
  settings backups and atomic rollback in Settings General, performance-at-a-glance summary and ultrawide quick
  controls with safe-area preview.
- Dedicated Keybind editor in Settings > Controls with separate keyboard and mouse and controller sections, key and
  controller conflict detection (including D-pad and pad labels), My Keybinds, single Indica Classic and Indica Modern
  preset mechanism with distinct Apply Indica Classic and Apply Indica Modern actions and hints that they set Walk on
  Left Alt (40% walk speed) and the sprint mode (holda for Classic, tap for Modern), Current layout reflecting Classic,
  Modern or Custom, the visible Walk row refreshing to Left Alt, per-device profiles in `%APPDATA%\Indica\keybinds\profiles.json`, save/apply/delete, reset,
  automatic keys backups and TrueKeys and KeysHeld locks; labels in all nine languages.
- Visible Safety page in Settings with persisted Safe launch toggle (default off; skips user mods, script hooks and
  QoL add-ons while keeping lists; one-shot Play once without mods remains), Stock graphics repair for Shared and all
  games or one game with timestamped backups and confirmation, and Restore backup for one target or Shared and all
  games across shared and game homes with status and partial-failure reporting; labels in all nine languages.

### Changed

- Rebased on the complete Coroq 1.5.1 base: TrueKeys keyboard and mouse support, 16:10 output, frame-rate limit
  steps 75/90/144, Expand all sections, VRAM guidance below 10 GB and upstream engine and launcher fixes. Indica's
  curated six-preset lineup replaces the upstream preset list.
- Version 0.3.1 across engine, launcher, CLI, MCP, installer and docs (`0.3.1.0` Windows file version); release
  tree, installer and update payload verify and include the pinned `qol/` folder (259 files including
  `qol/manifest.json`).
- Engine loads native QoL mods separately through `COROQ_QOL_MODS`, resolved only under
  `%LOCALAPPDATA%\Indica\qol\native`, independent of user `COROQ_MODS`; user mods load first, then QoL native mods,
  then host callbacks.

### Fixed

- QoL live rows that clash with a user hook name are suppressed while the warning stays visible; missing or invalid
  native QoL entries are logged without failing startup, and duplicates are refused.
- QoL downloads fail closed on offline errors, unsafe archive entries or pin mismatches, leave the previous install
  intact and clean temporary staging.
- Setup and VRAM guidance no longer mention the removed Performance preset; a cancelled Quick Play launch clears its
  pending fresh profile.
- Keybind editor now uses one preset mechanism: Indica Classic and Indica Modern with separate Apply Indica Classic and
  Apply Indica Modern actions, hints for Walk on Left Alt at 40% walk speed and the sprint mode (holda for Classic, tap
  for Modern), Current layout showing Classic, Modern or Custom, and the visible Walk row refreshing to Left Alt.

### Release engineering and limits

- `tools/indica-qol` pinned cache, layout, license, download-only separation and fail-closed tests pass; static
  installer checks and update build-tool tests pass. Live in-game validation of the QoL components and download-only
  add-ons, TrueKeys, and Ultrawide hardware validation remain pending.
- The PGO profile was recorded on frozen engine code `13e12842` (Coroq 1.5.1 base) using the automated six-zone
  `virage-reference` and five-zone `varied-weather-1` benchmark routes. Equal-weight merge: 17768608 bytes, SHA-256
  `64d1e3eff139d6fa2dea35e678e95555cd50b4d91c2464f99b6a43e2d3c38ba8`, 47035 functions, 7366 covered during training.
  The same profile was reused unchanged across the PS5 Pro contract/test-only rebuild (no recapture). The original
  capture gates passed; the default 1024 KiB per-function limit refused at 1066.2 KiB (`bind_all`), accepted with the
  documented `COROQ_PGO_MAX_FUNCTION_KB=1280` override. The final existing-profile rebuild ran upstream
  `engine/pgo/build.sh` with `COROQ_PGO_MAX_MISSING=0`, `COROQ_PGO_MAX_MISMATCH=0` and
  `COROQ_PGO_MAX_FUNCTION_KB=1280`: `PGO-REPORT.txt` 1,152 bytes, SHA-256
  `28acd2cbff85e95062d09751494da9d3410f9abdacb74f1286689b854ea742c0`; 0 functions without profile data (limit 0),
  0 mismatched (limit 0), freshness gate passed, `.text` 31.06 MiB to 31.06 MiB (+0.0%) against the previous build,
  largest function 1066.2 KiB and size guard passed (no function over 1280 KiB). Final engine 48,416,256 bytes,
  SHA-256 `9cb0e3fb5201097d69b3c0238d8d50f0abbfe2c29ac510e660d85b3af3758050`; watch 233,984 bytes, SHA-256
  `227064aa51130da046341a50d27d92285df7ac9a7ddafba7be6628010ded2bea`. The PS5 Pro contract/test-only addition was
  gated on this rebuild without recapture.
- All nine approved QoL items are included in 0.3.1: unified add-on manager and QoL Improvements group, preset
  library and history, Shader Prep screen, Safe launch modes and Stock graphics repair UI, settings/keybind/plugin
  backups and rollback, Keybind editor, ultrawide quick controls and preview, performance panel, and Steam and Quick
  Play improvements. God rays, old diagnostics and render changes remain deferred to separate later review.
- Installer and programs are unsigned; Windows SmartScreen may warn and Windows 11 Smart App Control blocks them
  without exception.

## [0.3.0] - 2026-12-24

First stable release, based on the complete Coroq 1.5.0 engine and launcher. It carries forward the RC.2 1.5.0 features,
fixes, presets, controls and isolated data folders, and adds the stable-release brand, overlay, icon, MCP and PGO work.

### Added

- OpenCode as a first-class MCP client: connect it from Settings › AI agents, or add Indica under `mcp.servers` in the
  global `opencode.json`; the configuration reloads live.
- Game window, taskbar, Alt-Tab and splash-window icons use the GTA VI logo supplied for the game; the launcher, setup and
  uninstall entry keep the Indica leaf.
- Stable builds default to the stable update channel and accept only the signed Indica stable feed; an explicit RC choice
  is preserved.

### Changed

- Restored the Purple Haze overlay inks in `figures.rs` for the F9/F10 performance overlay, shader preparation signs,
  benchmark graphs and the F10 inline FPS mini-graph; aligned the approved glass panel tint and edge polish.
- Product, launcher, engine, setup, changelog, release notes and documentation versions moved to stable `0.3.0`
  (`0.3.0.0` Windows file version), preserving RC1/RC2 history.

### Fixed

- Replaced the stock Coroq orange C + flame engine and watcher icon with the approved game icon.
- Restored the Purple Haze overlay palette regression introduced by the Coroq 1.5.0 rebase.

### Release engineering

- Packaging amendment: corrected the 0.3.0 packages to include the complete pinned external NVIDIA DLSS 5 Neural
  Rendering runtime (`native/streamline/nvngx_dlssnr.dll`, 266,424,944 bytes, SHA-256
  `2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f`); release-tree, packaging, payload and parity
  checks now fail closed when any pinned Streamline runtime file is missing or altered. Engine binaries and the PGO
  profile are unchanged.
- The PGO profile was recorded again on the frozen final stable engine (`03c13ba9`) after the brand and overlay changes
  using the automated six-zone `virage-reference` and five-zone `varied-weather-1` benchmark routes. Equal-weight merge:
  17,195,824 bytes, SHA-256 `1136818A3E3454DD99CC7C28AEB41A86741CE430C052195668D5654873B9C47D`, 45,626 functions,
  7,234 covered in training (lower than RC2's 8,227, recorded as measured). Upstream `build.sh` gates: 0 missing (limit
  499), 0 mismatched (limit 5), freshness and size guard passed; final non-instrumented engine 45,677,056 bytes, SHA-256
  `3fe5e62e902d9b87c8c8e94b390f9163f97abd805ff28f8be7797ec4e7dfa40a`; watch 233,984 bytes, SHA-256
  `6051ebaddd1ba74895d91e4c9c17c76fa460d025e7451d3e37b7a458ad66bf7a`.
- Stable updater verification covers default stable channel, exact signed stable feed and payload URL, production-key
  stable fixture (update detection, download/size/SHA-256/verify/stage/apply, current-version no-op, tampered and
  wrong-channel refusals), and RC1/RC2 in-place/updater simulations. Live publication remains a separate approval gate.
- OpenCode MCP configuration install/update/uninstall/refusal paths and Rust/C# tests passed; a live OpenCode handshake
  or window launch was not executed for this release.
- Game icon verification: 9-size RGBA ICO (16/20/24/32/40/48/64/128/256). Lanczos downscale leaves corner alpha 1,2,0,4
  in 20x20 and 3,4,0,1 in 24x24; the other 7 entries have zero corner alpha. Accepted non-blocking; engine and ICO were
  not edited after freeze.
- The pre-existing RC2 user-testing staging tree (`indica-coroq-rc2-20261224T1719`) was left untouched; all capture,
  build and test work used separate test-only working packages.

## [0.3.0 RC.2] - 2026-12-24

Second RC candidate, based on Coroq 1.5.0. This replaces the earlier RC.1 candidate (based on Coroq 1.4.2) and brings
Indica onto the complete Coroq 1.5.0 engine and launcher: four built-in presets (Series S, Series X, Ultra, Ultrawide),
Indica Classic and Indica Modern control presets (both bind Walk to Left Alt and set Walk speed to 40%; presets are
opt-in, fresh installs keep the stock controls until one is picked, and existing layout files without Walk show Custom
until Classic or Modern is re-selected; Coroq 1.5.0's Accelerate key, key ramps and per-context controller buttons are
preserved and editable; the legacy VODKA-only RightStickMouse bind is absent and unsupported), fresh Indica data
folders with no automatic import from legacy folders (manual migration optional), and the Coroq 1.5.0 engine and
launcher changes listed below. The shipped Coroq 1.5.0 profile cannot be applied reproducibly here (37,795 functions
without profile data even on a clean 1.5.0 baseline), so the RC.2 engine is built with a newly recorded profile on the
frozen Indica engine, verified with the unchanged upstream build gates (0 functions without profile data, 0 mismatched,
size guard passed). Upstream Coroq 1.5.0 attribution, copyright and GPL notices are preserved.

## [Unreleased]

Nothing yet.

## [1.5.1] - 2026-12-25

An "FPS first" preset, support for the TrueKeys keyboard and mouse mod, a picture that fills 16:10 screens, what should
be the end of the freezes of 1 to 5 seconds in the first session after the shaders are prepared, lower latency with a
frame rate limit and generated frames, shorter frames on PCs without Resizable BAR or with a Windows older than 11 24H2,
lighting that takes the GPU less time on the GeForce RTX and GTX 16, about 2 more FPS on CPUs with 8 cores and ray
tracing, less CPU work per frame with ray tracing off, about half as much data sent to the graphics card, a picture that
freezes about a fifth as long when Frame Warp is turned on, a farther world that no longer slows the game down once VRAM
is full, textures that load on time again on CPUs with 6 cores, and a likely fix for the blurry squares on Arc B cards.
Shaders prepared with 1.5.0 stay ready. The switches under Experimental are off for everyone.

### Added

- **Game (controls):** Coroq now works with TrueKeys, the keyboard and mouse mod. When it is in the game's folder, the
  engine finds and loads it, whatever its version, and leaves it the keyboard, the mouse and the key icons; speed,
  picture, F9, F10 and controllers stay Coroq's, and TrueKeys still draws its trigger pressure in the game. Upscaling
  works as before: TrueKeys takes the place of the game's FidelityFX loader and passes its calls on. A row then shows at
  the top of the controls, in the launcher and in F10: "Keyboard and mouse handled by" chooses between TrueKeys, the
  default, and Coroq, from the next launch. While TrueKeys has them, Coroq's own rows say so, and its shortcuts for
  sensitivity, the free cursor and the first-person view are off. The pointer is free in the launch window and in F10.
  F11 is still full screen, and Ctrl+F11 reaches TrueKeys (`COROQ_TRUEKEYS=0`: it stays in the folder and does not run).
- **Launcher:** The Mods tab of a game says whether TrueKeys is installed, with its version, a link to its page and the
  same choice. Coroq does not download or install it. The check of the game's files accepts it in place of the
  FidelityFX loader and never puts a file back; it warns when the game's own loader, which TrueKeys keeps beside it, is
  gone. The engine's log and the report's `system.txt` also give its version.
- **Launcher and in-game menu:** On a graphics card with less than 10 GB of VRAM, the page of a game set to Series X now
  says that Series X exceeds it and that Series S runs smoother there, with a button to switch. The cross removes that
  line for good, and the Console setting says it too. The VRAM estimate counted too little and could say that Series X
  fitted: on these cards it now counts 0.75 GB more in Series S and 1.2 GB more in Series X.
- **Picture:** On a 16:10 screen (2560x1600, 1920x1200, 2880x1800, 3840x2400), Screen (auto) now fills the whole screen.
  It gave a 16:9 picture between two black bars. The sides show as much as in 16:9, with more above and below, and the
  interface is laid out at the screen's shape. The picture keeps its width, 2560 pixels at most unless you choose more,
  so it has 11% more pixels: 1920x1080 becomes 1920x1200. The list of resolutions has the screen's own, up to 2160
  lines, and a 16:9 one chosen there stays 16:9 (`COROQ_SHAPE_TALL=0`: 16:9, as before).
- **Launcher and in-game menu:** The frame rate limit can also be 75, 90 or 144 FPS. Nothing came between 60 and 120
  FPS, nor between 120 and no limit.
- **Launcher and in-game menu:** A new preset, "FPS first", comes after Performance: more FPS without generated frames.
  No ray tracing, upscaling in Performance, draw distance at 70%, crowds and traffic at 50%, and the rest as in
  Performance. A card with less than 7 GB of VRAM keeps ray tracing, because without it the render targets there no
  longer share their memory. The frame rate limit and Low latency do not change. Ray tracing goes at the next launch,
  which the bar of the in-game menu says, and Undo puts every setting back. The same settings with upscaling off, on an
  RTX 5080 and a 16-core CPU, with the engine of 1.5.0: from 67 to 85 FPS in the city and from 65 to 77 on the highway,
  with ray tracing off before and after. On a simulated 8 GB card (that RTX 5080 held to the memory of an RTX 4060, 8
  cores, 16 GB of RAM, Series S at 1080p), the whole preset, upscaling included, gives 70 and 63 FPS, against 60 and 55
  in 1.5.0 with the settings that the launcher gives such a card: a quarter less GPU time, and about 1.7 GB less VRAM.
  Only the memory is held there, not the speed of the GPU, so a real card may gain another share.
- **Engine and performance:** Eight of the game's compute shaders, five for the diffuse light, one for the sky, one that
  denoises the reflections and one that puts the sun's shadows on the picture, have a version of our own, which writes
  the same picture to the bit with less work. On an RTX 5080, at native 1440p with ray tracing, they and the three below
  take 0.72 ms of GPU time off a whole frame in the city, 0.59 on the coast and 0.56 on the highway, the sum of two
  sessions, of which 0.10 to 0.15 for the sun's shadows. Less powerful cards have not been measured yet. On for the
  GeForce RTX and the GTX 16, with no shader to prepare again. Every other card keeps the game's own, and so does a card
  whose driver refuses ours, or that was lost in one of the last sessions (`COROQ_BY_HAND=0`: the game's everywhere;
  `1`: ours on every card; `COROQ_BY_HAND_SUN=0`: only the sun's shadows go back to the game's).
  `COROQ_TURNS=COROQ_BY_HAND:16f` with `COROQ_GPU_PROFILE=pass` compares the GPU time of each, ours and the game's, in
  one session.
- **Engine and performance:** Three more of the game's compute shaders have a version of our own: those that pick, for
  each point of view, the small pieces of objects that face it, are in view and are not hidden by what is already drawn.
  They keep the same pieces, in the same lists, with about half the work: 0.05 to 0.06 ms less per frame for the three.
  Same cards and same switch as the others, with no shader to prepare again (`COROQ_BY_HAND_SORTS=0`: only these three
  go back to the game's).
- **Diagnostics:** `COROQ_FRAME_CHAIN` names the pieces of shared loops by what they do (line `step`), gives the CPU
  cycles that every thread has taken so far (line `worked`, once a frame) and, with `COROQ_LISTS_NOTED`, the work of the
  threads that carry out what the game recorded and the time a submission waits for them. `COROQ_CPU_SAMPLER_OUT` adds a
  line `I` for each instruction it found running threads on, with its cycles, phase, thread and functions.
  `COROQ_LOCK_WAITS=1` also tells how long the locks of the game's file reads, of the ray tracing structures, of their
  memory, of the streamed geometry, of the table of the copies and of the textures shown are held, by which thread and
  who waited, and counts the buffers of the ray tracing structures in the memory that the kernel makes.
- **Diagnostics:** `COROQ_GPU_UPLOAD_HEAPS=small`, for tests, plays as on a card without Resizable BAR.
  `COROQ_ALIAS_POOL_DUMP=1` logs each picture and buffer of the game that shares memory with others: its size, its
  pages, how the card cuts it, and which of them get memory of their own and why. `COROQ_SHADOW_CENSUS=1` logs every ten
  seconds what a frame draws in its shadow maps, by kind, and how long recording it takes.
  `COROQ_WAIT_SPIN_US=0/5/10/50` with `COROQ_TURNS=COROQ_WAIT_SPIN_US:16f` compares how long the game's threads ask
  Windows before they sleep; the log now tells all of the time this takes, where it told about a thirteenth. The line
  about a long frame tells what sending the textures was made of. Every ten seconds, the log says how often the game's
  thread that brings textures and models in went round, its longest round and its idle time. `COROQ_STREAM_PRIORITY=1`,
  off, now only raises Coroq's own threads that write the lists of draws; it also raised the game's threads that had
  mapped memory, as `COROQ_MAPPING_PRIORITY=1` now does.
- **Diagnostics:** `COROQ_TURNS` can now compare `COROQ_INDIRECT_CLAMP_GROUP`, `COROQ_KEEP_TITLE_SCOPE` and
  `COROQ_UPLOADS_IN_CALL`, three small switches of the GPU's work that are off.
- **Engine and performance:** With ray tracing, a frame no longer waits for the thread that loads the world to look up
  the streamed geometry: it finds each piece in a table apart. On six or eight busy cores, that wait took up to 17 ms,
  in one late frame out of five. In one session on the highway with 8 cores imitated, the setting changing every second,
  there were 25 to 40% fewer small stutters, depending on how they are counted; the average frame did not change. Over a
  whole session on the same road, the final version has as many as 1.5.0: 189 a minute against 188
  (`COROQ_PIECES_READ_APART=0`: as before).
- **Memory and streaming:** On a PC without Resizable BAR, or with a Windows older than 11 24H2, where the GPU now
  fetches the game's graphics heap itself, the game is told that a piece of its work is over only once the engine has
  seen that the copies made for it are over too. The game writes in the same places again as soon as it is told. The GPU
  already does one after the other, so nothing should ever have to wait; the log counts the waits
  (`COROQ_FENCES_AFTER_COPIES=0`: the game is told without that check).
- **Engine and performance:** Without Resizable BAR, as with a GeForce GTX 10 to RTX 20 or on an older motherboard, and
  on any Windows before Windows 11 24H2, the GPU now fetches the constants and lists of each frame itself, from where
  the game writes them, into VRAM. The CPU no longer copies them first: the game's threads only note which 64 bytes they
  wrote, and the thread that sends the work has nothing left to sort or pack. With both cases simulated on a PC with an
  RTX 5080 and 6 cores, a frame takes 0.8 ms less in the city and 1.5 ms less on the highway without Resizable BAR, and
  about 0.6 ms less in both with it on an older Windows (`COROQ_HEAP_FETCHED=0`: as before; `all`, for trials: with
  Resizable BAR too; `COROQ_HEAP_FETCHED_WATCH=1`, for a short test, counts what the game writes over too soon).
- **Launcher and in-game menu:** New switch in Settings › General, "Expand all sections", off by default: the sections
  of a game's settings, the removed mods, the folders of the first start and the details after a stop are open from the
  start, and so is every section of F10 from the next launch (`COROQ_F10_EXPAND=1`, which wins when set by hand). The
  preview of a report still waits for a click, since it checks the PC and reads the log again. From an idea and a first
  version by Thanatosxps (BenchTests4K).

### Changed

- **Upscaling and frame generation:** With a frame rate limit and frames generated by DLSS or FSR, the game answers your
  controls up to 50 ms sooner: the frame that shows what you did is ready 48 to 54 ms after the start of the game's
  update instead of 102, with as many frames (RTX 5080, 60 FPS shown, DLSS ×2). Under a limit, the driver's low latency
  mode could stop making the game wait, and up to three frames were drawn ahead. Each now starts later, so that the GPU
  is done with it just before its turn; in return, a long update that the frames kept ready used to hide can show.
  Anti-Lag 2 and XeLL still do the waiting where they are at work (`COROQ_TICK_PACE_LIMIT=0`: as before; `1`: also
  without generated frames, while low latency is on; `COROQ_TURNS=COROQ_TICK_PACE_LIMIT:10` compares both in one
  session).
- **Engine and performance:** On CPUs with 6 cores and 12 threads, while other threads record the lighting, the threads
  of the game's update now go first until the end of its second long step, then leave the cores to the threads that
  record the frame. In one session held to 6 cores, turn by turn, frames were 0.9 ms shorter, and those late by 5 ms or
  more fell from 31 to 5 a minute in the city and from 204 to 127 on the highway. CPUs with 8 cores or more keep the
  priority for the whole update, which won more there (`COROQ_JOB_OPENING=0`: as before; `1` to `8`: that many steps).
  It stays off where the thread that brings the world in is not kept on time (`COROQ_WORLD_LOADER_PRIORITY=-1`): alone,
  it made frames lose up to 24% of their draws on the highway.
- **Engine and performance:** On CPUs with up to 6 cores, the game's urgent file reads are now served in the order it
  sent them, and first those whose answer it asks for. The game takes its batches in that order: one read early used to
  wait for an older one, and what it held back then reached the game all at once. In one drive on the highway with 6
  cores imitated, the setting changing by turns, 95% of the batches came within a time 24% shorter, and the frames in
  which 600 textures or more arrive at once went from 7.5 to 1.6 a minute. The average frame did not change
  (`COROQ_DSTORAGE_FIFO=0`: as before; `1`: on any PC).
- **Engine and performance:** About half as much data goes up to the GPU for each frame: 45 to 52 MB instead of 84 in
  the city and 93 on the highway with 1.5.0, on an RTX 5080 with Resizable BAR (counted by the driver, the game held to
  6 cores). Of the 12.9 MB that the game keeps from one frame to the next, only the pages that changed go up: a thread
  that no frame waits for compares them with a copy of 13 MB in RAM (`COROQ_LASTING_CHANGED_PAGES=0`: all of them, as
  before; `2`, for a test: eight pages are also read back each time). Of the buffers that it refills for each frame,
  only the pages written since the last time go up (`COROQ_TAKEN_CHANGED_PAGES=0`: whole buffers, as before).
- **Engine and performance:** The rest of that saving is for cards with 8 GB or more and Resizable BAR (GeForce, Radeon
  or Arc): the game writes its constants straight into VRAM, and the thread that prepares the rendering no longer copies
  10 MB per frame. On other cards they are copied as before, and the log says why. If the game ever writes or reads them
  in a way the engine does not know, the engine puts it right at once, logs it, and copies them again from the next
  start on (`COROQ_FRAME_PAGES_IN_CARD=0`: copied everywhere; `1`: in VRAM wherever the CPU reaches it; `2`, for a short
  test: also looks for writes and addresses that nothing told the engine of).
- **Memory and streaming:** Radeon RX 6000 cards with 8 GB of VRAM or less keep the ray tracing structures that come
  ready in the game's files whole again, as before 1.5.0. Making them smaller has never been checked on a real card of
  that series. By calculation, these cards take 150 to 300 MB more VRAM with ray tracing on. A row of the in-game menu
  still turns it on (`COROQ_RT_COMPACT_PREBUILT=1`).
- **Engine and performance:** On NVIDIA cards, the DLSS library now starts alongside the game, which only waits for it
  when it makes its upscaler. It held every launch up for about 3 seconds: on an RTX 5080, the window of the game comes
  2.6 s sooner and its first DLSS frame about 1.5 s. The first launch after an update of Coroq, the driver or the DLSS
  files waits as before, and so does any launch once two of them stopped while the library was starting. So do those
  with frame generation on and the upscaler off, and those that load MFG Unlocker: an RTX 40 by default, an RTX 20 or 30
  with DLSS frame generation (`COROQ_DLSS_START_AHEAD=0`: every launch waits, as before).
- **Engine and performance:** Without ray tracing, the game no longer goes through its whole scene in each frame to
  prepare what the rays would hit, since nothing reads it then. With an RTX 5080 on a PC limited to 6 cores, that is 6
  to 7 ms less CPU work per frame, and a frame takes about half a millisecond less in the city and on the highway. With
  ray tracing, nothing changes (`COROQ_RT_ABSENT_SCENE=0`: prepared in every frame, as before).
- **Engine and performance:** On CPUs with 8 cores or fewer, a thread of the game that has to wait now sleeps at once.
  It first asked again and again for 50 µs, in the place of a thread that had work: 2 to 3 ms of CPU time per frame, on
  a PC limited to 6, then 8 cores. Frames are 0.1 ms shorter there (`COROQ_WAIT_SPIN_US=50`: as before).
- **Memory and streaming:** On cards with 10 GB or less, the second copies of the lamps' shadow maps give their memory
  back eight at a time. After loading and after each change of upscaling mode, some 240 of them gave it back at once: 21
  to 27 ms, and a frame of 48 ms in one session of two (`COROQ_TWIN_PAGES_BACK`: how many at each submission; `0`: all
  at once, as before).
- **Memory and streaming:** When VRAM is full, the blocks of RAM that take the streamed geometry are now made ahead by a
  thread of their own, 32 MB at most and none on a PC short of RAM. The game waited about 9 ms for each: 46 times in
  three minutes of fast driving, on a simulated 8 GB card (`COROQ_PC_TILES_AHEAD=0`: as before).
- **Intel:** On Arc cards, the small passes that prepare the shapes of ray tracing, some 350 in a frame of the city, are
  now sent so that the GPU can run them side by side, as those that pose the characters already were. Not measured on an
  Arc yet (`COROQ_ARC_DISPATCH_OVERLAP=skinning`: the characters alone, as before; `0`: neither).
- **Launcher:** Updates and repairs no longer ask the copy of the releases on GitHub, which is closed: they come from
  the files of the release's page, then from the `downloads` branch of the same forge. `COROQ_UPDATE_MIRROR` can still
  name a copy elsewhere, and is empty unless the player sets it.
- **Releases:** The large files of a release are attached to its page and no longer lie in the repository, where they
  slowed the forge down: the `downloads` branch went from 3.6 GB to 61 MB. It keeps the checksums, file lists and notes,
  and the small updates for launchers up to 1.4.2. One of those launchers says that the files of the new version are not
  online yet when it needs the whole update: from 1.3.0 or older, or once a file of Coroq was changed. `CoroqSetup.exe`
  then installs the new version over the old one, and keeps saves and settings. The copy of the source on Radicle goes
  without `bin/`, the prebuilt programs and libraries, from this version on: its history would soon weigh more than the
  500 MiB that a node takes at once.
- **Diagnostics:** After a session that ends with the GPU lost, the traces that tell where it stopped stay on until a
  session as long as that one ends well, for three sessions at most, and no longer for the next one only. Sessions with
  these traces have fewer FPS (`COROQ_DRED_SESSIONS=0`: the next session only, as before).
- **Launcher:** After an update or a new graphics driver, the game's page and the window before Play say why the shaders
  are prepared again for as long as the preparation runs. They said so only until it began, which is at once with
  **Update and play**.
- **Shaders:** On a new PC, the reading of the game's shaders that comes before their first preparation is shorter: it
  ends 1 second, not 10, after the game last asked for a new shader, once the list is as long as at every start of the
  game. Any other length still waits 10 seconds (`COROQ_PREPARE_BY_COUNT=0`: 10 seconds each time, as before).
- **Performance panel and in-game menu:** With F10 open, the F9 panel no longer goes away when it is too wide to fit
  beside the menu, as its advanced view is at 1080p and 1440p: the simple view takes its place until F10 closes
  (`COROQ_PANEL_SMALL_BESIDE_MENU=0`: as before).

### Removed

- **Engine and performance:** `COROQ_DSTORAGE_SHARE` is gone. It gave the game's normal file queues more readers, for
  trials, but the game asks for everything on its urgent queues: there was nothing to share.

### Fixed

- **Engine and performance:** On CPUs with fewer than 8 cores, the game's world comes in on time again. The game's
  thread that brings textures and models in ranks below the others, and in 1.5.0 a busy CPU no longer gave it its turn:
  in a game held to 6 cores, on the highway, a billboard was still blurry as the car passed it, and frames had 5% fewer
  draws than with 8 or 16 cores. Once one of its rounds has lasted 33 ms, that thread now has the rank of the others
  until it has caught up. Over a whole flight, frames have all their draws again, the billboard is sharp, and frames
  late by 5 ms or more fell from 172 to 76 a minute on the highway. Drawing it all takes about 0.5 ms more per frame
  there: 43.8 FPS on our PC held to 6 cores, against 44.8 in 1.5.0 (`COROQ_WORLD_LOADER_PRIORITY=-1`: as before; `late`:
  this rule on any CPU; `0` or `1`: the rank of the others all the time, or the one above).
- **In-game menu:** When VRAM ran short, F10 advised full texture detail to turn the low-VRAM profile off, even where a
  lower level was already chosen and that profile changed nothing. Full detail would have filled the card further. That
  advice now only shows while the profile takes something off the textures.
- **Upscaling and frame generation:** A change of upscaling mode now counts the VRAM that other programs hold before it
  keeps NVIDIA's components of the former mode beside the new ones. With 2 GB held by others on a 16 GB card, Windows
  moved 128 MB of the game to RAM and took them back five seconds later, in one frame of 107 ms
  (`COROQ_CHANGE_BESIDE_OTHERS=0`: the game's own budget alone, as before).
- **Upscaling and frame generation:** Turning on Frame Warp in the in-game menu now stops the game for 52 ms instead of
  261, measured in the game on an RTX 5080. A thread of its own makes its shaders as soon as it is turned on, and frames
  are shown as drawn until they are ready (`COROQ_FRAME_WARP_AHEAD=0`: made by the thread that shows frames, as before).
- **Engine and performance:** On CPUs with up to 6 fast cores, frames are shorter and more even while the game brings
  textures in. A thread of its own now shows the new levels of a texture once the GPU has them, and lets the old ones
  go. The thread that sends the work to the GPU did it, one texture after the other, and a thousand of them can be ready
  at once. Until then a texture is shown with its old levels, as before (`COROQ_SLOTS_APART=0`: done by the sending
  thread; `1`: by a thread of its own on any CPU).
- **Intel:** With ray tracing on, which the launcher leaves off on these cards, the pictures that the game draws in turn
  no longer share memory on an Arc with 12 GB or less. On an Arc, such pictures can show clouds of color on floors,
  metal and glass. Each now has memory of its own, as with ray tracing off: about 400 MB more on an 8 GB card, by
  calculation. Known from players with an Arc, not tried on one by us (`COROQ_ALIAS_SHARE=1`, or "Shared surface memory"
  set to On: as before).
- **Engine and performance:** The first session after the shaders were prepared could freeze for 1 to 5 seconds, a dozen
  times in its first minute. The engine still compiles big shaders behind the game then, and a shader that was ready on
  disk could wait for a compile it had nothing to do with: one in 256 was taken for a relative of each. Only shaders
  that share their code now wait for each other. In the one session played since then, on an RTX 5080 and a PC held to 6
  cores, the longest frame took 102 ms (`COROQ_SHADER_GATE=striped`: as before; `0`: none waits).
- **Memory and streaming:** With the world shown farther than on the console, the extra distance is now also given up
  while VRAM is full, a third at a time: after 10 seconds at 98% of what the card may hold, or 5 seconds over it. It
  comes back a third at a time, after 30 seconds with room. Until now only the game's own streaming memory counted: on
  an RTX 5080 with the settings of the `5090-dlaa` preset, a drive through the city lost two thirds of its FPS the
  second VRAM passed its limit, and did not get them back before its end, nearly two minutes later. The same goes for a
  farther world set with "Object detail distance" alone (`COROQ_LOD_YIELD_CARD=0`: as before), and when one of the
  game's reserves of requested objects, or its main heap, is 90% full (`COROQ_LOD_YIELD_RESERVES=0`: as before).
- **Memory and streaming:** With a large page file, the engine no longer takes the PC for short of memory while it has 4
  GB or more left. It went by a tenth of all that Windows can promise, 15 GB of 150, and then let go of the pipelines
  and textures kept for later and made them again during play, with waits on the screen. A PC whose limit is under 40 GB
  is judged as before (`COROQ_PRESSURE_MOST_MB=0`: the former rule).
- **Engine and performance:** With the world shown farther than on the console, the game's main heap is 512 MB larger.
  The game stops when it is full, and it was at 87% on a player's PC with the `5090-dlaa` preset. RAM is only taken as
  the game fills it (`COROQ_MAIN_HEAP_ROOM=0`: the game's size; `=1`: larger at any distance).
- **Intel:** On Arc B cards with ray tracing, water, reflections and bounced light could come out in blurry squares.
  These cards lose most of the counts that 17 of the engine's own shaders added as bytes through a view of whole
  numbers, so many rays were never lit; they now add through a view of bytes. Not confirmed on a real Arc card yet
  (`COROQ_ARC_RAW_COUNTERS=0`: as before).
- **Intel:** On Arc cards, some 400 of the game's pipelines, mostly decals and cut-out materials, leave pixels out
  beside a color target that they mask. On an Arc B580 with driver 32.0.101.9175, Intel's compiler reads a wrong address
  on them, and Coroq then went on without what they draw. Such a target is now written with what it already holds, which
  changes nothing in the picture, and what this driver had made Coroq leave out is made again. Pipelines prepared by
  1.5.0 load as they were prepared, instead of being compiled again in play. Known from players of an Arc, not tried on
  one by us (`COROQ_ARC_MASKED_TARGETS=0`: as before).
- **Engine and performance:** "Shader compiler threads" now only counts during play, as its help says. It also held back
  loading: the RTX 5090 presets choose 4 threads, and on 8 cores, which can use 14, a first game took over four minutes
  to load (`COROQ_PIPELINE_SETTING_IN_PLAY=0`: from the start, as before).
- **Shaders:** The sun shadows of objects that show both their faces are now prepared ahead at every Sun shadow quality:
  at those where no game had drawn them, each was compiled while you played. The next preparation makes up to 63 more
  shaders on Series X, 77 on Series S.
- **Launcher:** The language chosen in F10 is now kept when the game is restarted from F10. F10 came back in its former
  language, and the launcher kept that one too. The same could happen when the launcher wrote a setting of its own just
  before the end of a game.
- **Launcher:** On NVIDIA cards, when Windows has emptied its shader cache, the launcher now sees it when it opens or
  comes back to the front, counts what is left to prepare, then prepares it in the background and says why. The page
  still said that the shaders were ready, until Play was pressed (`COROQ_PREP_WINDOWS_CACHE=0`: neither the launcher nor
  the engine looks).
- **Launcher:** The time left while shaders are prepared is now close to the actual time. The longest shaders are made
  first, and the launcher took their pace for that of all the others: three minutes into a first preparation of six, it
  announced more than twenty. The time announced before a first preparation was too short; it is now 5 to 8 minutes on
  16 cores and 10 to 16 on 8. It also counts the threads that the card's driver is given, on Radeon and Intel Arc cards
  too.
- **Launcher:** Closed just after a game, while it prepares the shaders that game showed, the launcher now closes once
  the preparation under way stops. It stayed open and went on to another preparation, so it had to be closed a second
  time.
- **Launcher:** Pressing Play while the launcher stops a preparation in order to close now keeps it open. The game
  started, then the launcher closed by itself once a later preparation ended.
- **Launcher:** Play, pressed while shaders are being prepared, now ends the preparation in about 3 seconds: 3.1 to 3.3
  in three trials on an RTX 5080, where one took 18.9 before. The preparation waited for every shader under way, and now
  gives them two seconds. Those it leaves are made at the next preparation, and those already made are kept
  (`COROQ_PREP_STOP_S=0`: as before).
- **Launcher:** A benchmark now counts its 90 seconds to load its script, and its 300 to reach the game's world, from
  the start of the game. They ran from the click: when shaders had to be made first for more than a minute and a half,
  it was stopped before the game was there, with "The benchmark's hook could not start".
- **In-game menu:** When some changes wait for the next launch and others for a short pause, the bar of the in-game menu
  now names the first ones first, and says so, even with no room for all of them. It said "Upscaling, +5" and nothing of
  ray tracing, the one that waited for the next launch.
- **Launcher:** In **What's new**, a known issue that both the installed version and an earlier one name is now said
  once, beside the notes. The page of the earlier version showed it twice.
- **Diagnostics:** With Resizable BAR, when the GPU is lost and Windows takes its memory away during a write, the report
  now names the lost GPU, with its reason, and the saves being written are finished. It told of a crash.
- **Performance panel and in-game menu:** The F9 panel now follows what you change in F10. With the upscaler off and
  generated frames, it says "DLSS, for generation": DLSS, or FSR, goes on at the game's own render size there, because
  frame generation needs it, and the panel still said "DLSS Quality, upscaling". Another upscaler is named at the next
  count, every half-second, and a new frame rate limit shows within a second; it took up to two.
- **Performance panel and in-game menu:** The F9 panel now says that DLSS generates no frames while F10 is open, which
  is why the FPS drop.
- **Launcher:** While the rest of a game's shaders is prepared, its page now says "Ready to play", and that the rest is
  done after the game if you play. There was only a bar and a time left, as if you had to wait.
- **Launcher:** Going back to the previous version now waits up to ten seconds for a file that another program holds,
  such as OneDrive while it syncs the folder, then names it and leaves the button there, instead of refusing at once and
  hiding the button until the next start. The clean-up at the start of the launcher no longer removes that version, kept
  for **Go back**, when its list of files is held at that instant. With Coroq in a folder that OneDrive keeps, **Go
  back** is still offered once OneDrive has taken the folder of the previous version: the launcher took it for a link,
  and never removed it either.
- **Launcher:** On an exFAT disk or in a OneDrive folder, a PC that went off just as an update, a repair or a return to
  the previous version replaced `Coroq.exe` or `coroq-desktop.exe` could be left without that file. The former program
  is now copied aside first, and the new one takes its place in one step, as on other disks.
- **Launcher:** The preview channel, which reads the pages of the last twenty releases at once, accepts up to 4 MiB
  instead of 1. With pages as long as that of 1.5.0, it would have stopped finding updates after about a dozen releases.
- **Launcher:** `launcher.log` no longer marks as a warning a line that says nothing failed, such as `failed=0`.
- **Diagnostics:** `dispatched-keys.txt`, the compute shaders a game used, also lists those that take a second or more
  to compile. The report of a lost GPU gives the state Windows holds for it (hung, faulted, faulted on a page out of its
  reach, or unknown), and says when the memory pages of the pictures that share memory were last mapped. The lines of
  `COROQ_FRAME_CHAIN` leave a thread that tells little of what it does and go on with the game's frames.
  `coroq-engine frame-replay` puts back all the game keeps beside its descriptors, which `--tables` and `--reads` look
  at too: the constants of its short-lived pages stayed those of the start of the recording, and the frames of a real
  scene came out wrong.
- **Low latency:** With NVIDIA Reflex on and no frame rate limit, a loading screen no longer costs 3 to 4 FPS for more
  than a minute of play, as it could now and then. While the GPU sets the pace, Coroq leaves out the driver's sleep, and
  gives it back when finished frames wait for the screen. They do on a loading screen, and the sleep then stayed for
  4,800 frames of the game. It is now left out again as soon as the world is drawn, also after a menu or a loading
  screen held by V-Sync or by the frame rate limit. When it comes back during play, it stays for 600 frames, then twice
  as many each time, up to 4,800 (`COROQ_REFLEX_SCREEN_AGAIN=0`: as before).
- **Launcher:** After an update, the previous version is no longer lost, and **Go back** is still offered, when an
  antivirus or another program is reading one of its files. The launcher tries again for about three seconds, then takes
  the files one by one and copies the one being read; `launcher.log` says why when it still cannot. The version being
  replaced does this work, so it counts from the next update on.
- **Launcher:** **Start again**, for a starting point, no longer deletes the saves played from it when an antivirus or
  another program is reading them. It could, all but the copy made just before. The launcher now tries again for a few
  seconds, puts the played saves back when it cannot go on, and deletes nothing until they are back; if even that fails,
  `launcher.log` names the folder that keeps them.

### Experimental

- `COROQ_JOB_FRONT=3+1`, on 6 cores: once an update of the game has started, three of its eight main task threads and
  one of the five others stay in front of the threads that record the frame. On the highway, 175 frames a minute were
  late by 5 ms or more with it, and 75 without, at the same frame rate. Several values between slashes, such as
  `0/2+1/3+1`, take turns.
- `COROQ_WRITTEN_SLOTS_AHEAD=1`: a thread of its own makes the texture slots that the game writes, from the eighth on,
  while the game writes more of them. In the long frames of the city and the highway, one submission met 1,500 to 6,000
  of them and stood 7 to 17 ms.
- `COROQ_SMALL_OBJECTS=<pixels>`: what is smaller than that in a shadow of the sun or a lamp, or in a reflection, is
  left out of that view and of no other. The picture and the mirrors only lose what is smaller than one pixel of the
  screen. `COROQ_SMALL_OBJECTS_IN=sun,lamps` keeps it to some views (`picture`, `sun`, `lamps`, `reflections`,
  `mirrors`), and `COROQ_SMALL_OBJECTS=count` only counts.
- `COROQ_DEPTH_FIRST=1`: the trees and the grass are drawn twice, their depth first, then their colors, only where a
  leaf is the one seen. The picture is the same: a pipeline goes twice only once the GPU has counted the same pixels
  both ways (`auto`: the GPU is timed both ways every ten seconds, and the shorter one stays; `<phase>,<phase>`: other
  phases of the frame).
- `COROQ_PRECOMPILE_MORE_PROCS=1`: the shaders are prepared in up to twice as many programs, each with half the threads,
  as far as the free RAM allows. In a preparation of 10,112 shaders, the wait for NVIDIA's driver took 73 to 125 of the
  192 seconds.
- `COROQ_DSTORAGE_AHEAD=1`: as soon as the game sends a batch of file reads, Windows is asked for them, up to 64 MB
  ahead, so that the bytes are in RAM when a reader gets to them. In a recorded drive replayed as on eight cores, 95% of
  the batches came within a time about 20% shorter, but the longest frames took up to 1 ms more.
- `COROQ_STICK_LATE=1`: the sticks are read once more when the camera moves, some 10 ms after the start of the update,
  for the camera alone.
- `COROQ_PREP_DRIVER_ABREAST=1`: in a shader preparation that uses every thread, the driver's threads compile beside
  those of the preparation, so that less is left to wait for at the end (51 to 76 seconds in four preparations). Nothing
  changes on a Radeon. The log now says how much the driver compiled before that wait and during it, and what it
  compiled beside the preparation is taken off the five minutes that the wait may last.
- `COROQ_FG_EVERY_MODE=1`: one DLSS frame generation serves every upscaling mode, instead of another made at each change
  of mode, some 0.3 s of NVIDIA's work. On an RTX 5080 at 1440p, the picture is the same to the bit, and the game
  freezes about 0.1 s less on the way to Quality, but not on the way to DLAA. RTX 40, HDR and 4K have not been looked
  at.
- `COROQ_LEVEL_LISTS=1`: when the game changes the levels of many textures at once, several threads write the copies, a
  list for 64 textures or more each, instead of the thread that sends the work to the GPU.
- `COROQ_NEEDED_FIRST=1`: a game started before its shaders are prepared only waits for the most useful ones, about
  3,800 instead of 10,100 (another number: that many of the most often met). The rest is made behind the game, 1 to 4 at
  once (`COROQ_NEEDED_BEHIND`), and Play in the launcher works that way too (`COROQ_BENCH_PLAY_NOW=1`: a benchmark as
  well). In one first start held to 8 cores, the wait fell from more than 9 minutes to 6, but the game then stopped five
  times, once for 1.8 s.
- `COROQ_COMPILE_EIGHT_UP_TO_MB`: up to how much RAM a PC compiles at most eight shaders at once while a game loads
  (33280; `0`: no such limit).
- `COROQ_STORAGE_HELPERS=1`: when many of the game's file reads wait, up to four threads of low priority join those that
  serve them. With 6 cores, these were served no faster.
- `COROQ_RENDER_PRIORITY=2` or `=15`, for 6 cores: the thread that hands out the frame's work gets the rank of the
  game's update, or one above it.
- `COROQ_LISTS_DEMAND_PRIORITY=1`, for 8 cores: a thread that others wait for takes the priority of the highest of them
  until its list is done.
- `COROQ_LONG_PHASES_FIRST=4000`, for 8 cores: a phase of the recording expected to take that many microseconds or more
  goes before the game's other threads.
- `COROQ_CONSOLE_PACE=1,2`: work that the console does 30 times a second with ray tracing no longer runs in every frame
  from 45 FPS on: `1` the light probes, `2` the last of the sun's four shadow maps, for what stands more than 44 m away.
- `COROQ_EVEN_PICTURES=1`, with `COROQ_CONSOLE_PACE`: a frame that is done early is shown up to 1 ms later, so that all
  of them follow each other at one pace.
- `COROQ_STREAM_PACE=30`: the game looks for what to load and what to give back 30 times a second, as on the console,
  and not in every frame.
- `COROQ_OBJECT_DISTANCES=series-s`, for 6 to 8 cores: on Series X too, terrain, pieces of the environment and grass get
  simpler, or go out, as near as on Series S.
- `COROQ_UPDATE_AHEAD=1`: the threads of the game's update ask the memory in advance for the data of up to eight
  objects, so that the waits pass together.
- `COROQ_LISTS_ONE_PASS=1`: the lists of textures, buffers and constants that a program reads are written in one pass
  for each draw, and not kept for the next.
- `COROQ_COPIES_DURING_CHANGES=1`: a thread finds the copy of a game buffer while another one adds or removes a
  different copy, instead of waiting for it.
- `COROQ_PROMOTED_AT_ONCE=1`: the addresses of the constants and small buffers of a draw are computed in one loop, and
  not kept for the next.
- `COROQ_SYSTEMS_AHEAD=1`: the memory is asked in advance for what the small tasks of the game's update work on, one
  group of things after the other.
- `COROQ_VIEW_MARGIN=<degrees>`, 8 at the most, or four numbers (left, right, up, down): the game looks for the objects
  of its main view that far beyond the edges of the picture, which stays the same. `auto`, which `COROQ_MIDDLE_IMAGE`
  asks for by itself: what the camera sees if it goes on turning for half a step; `0`: never. For the plants, lamps and
  lights it finds by groups too (`COROQ_VIEW_MARGIN_LISTS`: `0`, none of them; `plants`, the plants alone; `lamps`, the
  lamps and the lights).
- `COROQ_LASTING_IN_CARD=1`, with Resizable BAR: the 12.9 MB that the game keeps from one frame to the next live in
  VRAM, where it writes what changes, and nothing is compared, copied or kept twice (`auto`: on cards with 8 GB or more
  only; `2`, for a short test: also looks for their former addresses).
- `COROQ_IMAGE_HEAPS_IN_PLACE=1`, with Resizable BAR: what the game writes in the three heaps it fills for each frame
  goes in place at once, never through the copy queue.
- `COROQ_TAKEN_DIRECT=1`, with Resizable BAR or shared memory: the buffers that the game refills for each frame are
  written once, straight into VRAM, instead of twice.
- `COROQ_ARC_LIST_COST=1`, for Arc B cards and the Arc 140V: the game's long lists are cut by what they really write,
  not by what the game asks, about a hundred cuts fewer in a frame of the city (`2`: as today, but barriers, copies,
  clears and ray tracing builds count too).
- `COROQ_ARC_ONE_STOCK=1`, for the same cards: the memory that the driver writes command lists into comes from one stock
  shared by all threads, so that the driver is asked for less of it. `COROQ_ARC_PARTS_OPENED_LATE=1`: the parts that a
  long list is cut into are opened by the engine's threads that write them, not by the game's.
- `COROQ_ALIAS_TILES=auto`, for NVIDIA cards with 10 GB or less: the pictures that the game draws in turn share VRAM
  page by page, as on the console, not block by block (`1`: on every card; `COROQ_ALIAS_KEEPERS_SHARE=1`: those it goes
  on with too). `COROQ_ALIAS_TILES_BUFFERS=1` or `2`: its buffers as well. One thread now maps all these pages.
- `COROQ_COLD_TARGETS=1`: when VRAM is nearly full, the pictures that the game has not drawn for 10 seconds are the
  first that Windows may move to RAM.
- `COROQ_COPY_SLAB_ONE_MAKER=1`: when several threads need a new heap of small buffers in VRAM at once, one makes it for
  all.
- `COROQ_HEAP_BY_DRIVER=1`, for Windows 10, Windows 11 before 24H2 and NVIDIA cards without Resizable BAR: the game's
  graphics heap, and the constants and tables that every draw reads, go in VRAM that the driver lets the CPU write
  (`COROQ_TABLES_BY_DRIVER=0`: not the tables; `=1`: the tables alone).
- `COROQ_GRAPHICS_HEAP_IN_PLACE=1`: integrated graphics read the constants and lists of each frame where the game writes
  them (`all`: any card).
- `COROQ_GEOMETRY_IN_PLACE=1`: integrated graphics read the game's geometry where it is, 0.7 GB less RAM by calculation,
  but slower (`all`: any card). Nothing that the game writes meanwhile is lost any more, as it could be in 1.5.0 and
  still can with `COROQ_DIRECT_READS`.
- `COROQ_TEXTURES_FIRST=1`: when VRAM is full, streamed geometry goes to RAM before the textures on screen do.
- `COROQ_EVACUATION_UNLOCKED=1`: emptying a heap of textures no longer holds the lock that the game's texture work waits
  for.
- `COROQ_UPLOAD_HEAPS_SMALL_IN_PLAY=1`: once the world shows, the upload heaps made ahead in RAM are of 32 MB, not 128.
- `COROQ_DLSS_CONTEXT_AHEAD=1`: the game makes its upscaler without waiting for the DLSS library; the first frame that
  needs DLSS waits instead.
- `COROQ_MFG_UNLOCKER_BESIDE=1`, for RTX 40 cards: DLSS also starts alongside the game when MFG Unlocker is loaded.
- `COROQ_TEXTURES_BY_USE=count`: nothing moves; every five seconds, the log says how much of the streamed textures the
  draws use, in VRAM and in RAM, and what a sort by use would move.
- `COROQ_GEOMETRY_BY_USE=1`: when VRAM cannot hold all the streamed geometry, the blocks that the draws use the most
  take the place of those they use the least (`rays`: what ray tracing uses stays; `count`: nothing moves, the log says
  what would).
- To compare both in one session, `COROQ_TURNS=` takes `COROQ_JOB_FRONT:16f`, `COROQ_NEEDED_BEHIND:5`,
  `COROQ_STORAGE_HELPERS:10`, `COROQ_RENDER_PRIORITY:16f`, `COROQ_LISTS_DEMAND_PRIORITY:64f`,
  `COROQ_LONG_PHASES_FIRST:32f`, `COROQ_CONSOLE_PACE:20`, `COROQ_STREAM_PACE:16f`, `COROQ_OBJECT_DISTANCES:20`,
  `COROQ_TAKEN_DIRECT:16f`, `COROQ_TABLES_BY_DRIVER:1`, `COROQ_UPDATE_AHEAD:10`, `COROQ_SYSTEMS_AHEAD:16f`,
  `COROQ_LISTS_ONE_PASS:16f`, `COROQ_PROMOTED_AT_ONCE:32f`, `COROQ_EVEN_PICTURES:10`, `COROQ_VIEW_MARGIN:10`,
  `COROQ_SMALL_OBJECTS:10`, `COROQ_WRITTEN_SLOTS_AHEAD:4`, `COROQ_DSTORAGE_AHEAD:10`, `COROQ_STICK_LATE:10w`,
  `COROQ_LEVEL_LISTS:2`, `COROQ_LASTING_IN_CARD:10`, `COROQ_IMAGE_HEAPS_IN_PLACE:8f` or
  `COROQ_COPIES_DURING_CHANGES:16f`.

## [1.5.0] - 2026-12-24

More FPS, CPUs with 6 or 8 cores included, cleaner generated frames on RTX 50 cards, loading that no longer gets stuck
on CPUs with 6 cores or fewer, smoother frame generation on GeForce cards, a crash with the RTX 5090 presets fixed,
GeForce GTX 10 and Radeon RX 5000 cards accepted, with their mesh shaders emulated, lower VRAM usage on cards with 8 to
10 GB, lower RAM usage, the light of the sky back in the shade with ray tracing off, FSR 4 Light, and FSR 4 on more
cards, faster startup and loading, shorter freezes when switching DLSS, FSR or XeSS modes, lighter shaders on Radeon
cards, the surfaces that Arc A cards were missing, sharper reflections on polished floors with DLSS Ray Reconstruction,
controller buttons of their own for vehicles, boats and aircraft, DLSS 5 confirmed on a real RTX 4090, better advice in
the launcher, and a save import that finds more and loses nothing. Shaders are prepared once more, at the first launch
after the update.

### Added

- **Launcher and in-game menu:** "FSR version" now comes right after Upscaling and names the version recommended for
  your card, with the AMD driver it needs: 26.10.1 or newer. In the launcher, one click turns it on. What the card
  cannot run is grayed out. After a crash, "Turn back on" restores the version you had chosen.
- **Launcher and in-game menu:** When you pick a preset, your own settings now stay in the list as Custom: try as many
  presets as you like, then pick Custom to get every one of your settings back, even days later. If you change something
  in the meantime, those settings take their place in the list. They used to be lost after a second preset, and Undo
  only went one step back. Each game and each player keep their own (`COROQ_PRESET_CUSTOM=0`: not in the list).
- **Launcher and in-game menu:** New keyboard setting under Vehicles and steering, Accelerate key. On Gradual, the
  throttle of a car, a bike or a boat opens over 0.7 seconds while you hold the key, as with a controller trigger. It
  closes three times as fast when you let go, and at once when you brake. Instant, the default, goes straight to full
  throttle as before, and so does a mouse button. In `overlay.toml`, `gas_ramp` sets another duration, from 100 to 3000
  ms.
- **Launcher and in-game menu:** You can now set different controller buttons on foot, in vehicles, in boats and in
  aircraft. Under Controller buttons, the new "Buttons for" list sets which ones you are changing. The game switches
  layouts on its own when you get in or out, and a button held at that moment keeps its role until you release it.
  Vehicles, boats and aircraft use the on-foot buttons until you change one; as a passenger and in menus, the on-foot
  buttons always apply. The button icons shown by the game stay the same. In `overlay.toml`, the sections are
  `[pad.vehicle]`, `[pad.boat]` and `[pad.aircraft]`, in the same format as `[pad]` (`COROQ_PAD_CONTEXTS=0`: the same
  buttons everywhere, as before).
- **Launcher:** When DLSS 5's file, `nvngx_dlssnr.dll`, is missing, changed or not signed by NVIDIA, its row now also
  offers "Choose the file…", for PCs where Repair cannot download it. The file you choose is checked first: on an RTX
  50, any version of the model signed by NVIDIA is accepted; on an RTX 40, only the one that comes with Coroq. When it
  is refused, the launcher says why. Your file is copied, never moved or changed, and DLSS 5 can be turned on without
  restarting the launcher. The row no longer shows a memory cost while DLSS 5 cannot run.
- **Launcher:** The PC checks now tell you when your RAM runs in single channel, which halves the speed at which the CPU
  reads it: a PC with a single memory stick, or two sticks in neighboring slots. The row says what to do. It says
  nothing when the motherboard does not name its slots clearly, or when the memory is soldered.
- **Launcher:** When the game stops without a report of its own, the launcher now looks up the calls of that session in
  `crashes.log`, which the engine writes even when its memory is damaged, and names the module that found the damage.
  This also works for earlier stops, and with an earlier engine (`COROQ_CRASH_LOG_READ=0`: as before).
- **Launcher:** "Copy a summary", in the window shown after the game stops, now also includes the last calls before it,
  as module names and offsets: a pasted message is enough to know where the game stopped.
- **Launcher:** Settings › This PC and the message after a crash now say when a 13th or 14th generation Intel Core
  desktop processor still runs old microcode and needs the latest BIOS. Without that update, these processors can crash
  games, especially while shaders are being prepared, and the launcher could only suggest a new graphics driver
  (`COROQ_MICROCODE_ADVICE=0`: not said).
- **Launcher:** Text size, in Settings › General: Small, Medium (115%) or Large (130%). Text, buttons and images grow
  together, right away, in the launcher and in the windows it opens. In a small window, the size is limited to what
  fits, and the setting says so. Nothing changes until you pick another size.
- **Launcher:** VIrage, the tool that takes the benchmark's measurements, is now named, with its logo: in the
  benchmark's window, under the results of a run and in About. The window and About open its page. Its name never
  appears in the game.
- **Engine and performance:** `COROQ_DEFERRED_WAKE=1024`, off by default and still being measured: the game's draws
  reach the driver through threads of their own, woken for every 256 calls, about 500 times per frame. With the switch,
  a thread is woken once 1,024 calls of a list are waiting, or when the list ends, and whoever needs them sooner plays
  them itself. The image is the same. Fewer wake-ups leave more of the CPU to the game, especially on 6 and 8 cores.
- **Engine and performance:** `COROQ_VIEWS_BY_PLACE=1`, off by default and still being measured. In a frame of the city,
  lighting hands the GPU some 40,000 views of textures and buffers, one shader after another, nearly always the same
  ones at the same places of the game's tables, and the engine looks each of them up every time. With the switch, it
  hands a view over again as it was found, for as long as nothing has changed at its place, and a set of the same views
  is created once for all the shaders of a command list. In our tests, a compute pass that puts the traced light
  together takes 8.2 microseconds of CPU time instead of 9.8, and the GPU is asked for the same things.
  `COROQ_TURNS=COROQ_VIEWS_BY_PLACE:2f` compares both in one session.
- **Engine and performance:** `COROQ_PROGRAM_MEMORY_AHEAD=1`, off by default and still being measured. Lighting goes
  through hundreds of shaders per frame, and what the engine knows about each one is read from RAM again every time,
  with the CPU waiting for it. The same shaders follow each other from frame to frame. With the switch, the engine asks
  for what it will read about the next shader while it still works on the one before. The GPU is asked for the same
  things. `COROQ_TURNS=COROQ_PROGRAM_MEMORY_AHEAD:8f` compares both in one session.
- **Engine and performance:** `COROQ_LIGHTING_CORE=auto`, off by default and still being measured, gives the thread that
  prepares the lighting a CPU core of its own, but only while the game's update is ready well before the rest of the
  frame: from 0.7 ms on, until that falls under 0.2. The core is taken from the update's threads, so nothing changes on
  a PC where the frame waits for the update. The log says how far ahead of the rest the update is ready.
- **Engine and performance:** `COROQ_PIPELINES_GIVE_WAY=1`, off by default and still being measured: while the game
  loads, the threads that compile its shaders in advance run at a lower priority than its own, except for a shader it is
  waiting for. They fill the CPU at that moment, at the same priority as the game. Loading is expected to end sooner,
  mostly on CPUs with 4 to 8 cores.
- **Engine and performance:** `COROQ_PHASES_LEAVE_S=3`, off by default and still being measured: when the world starts
  to load, the game no longer waits for every shader pipeline drawn in earlier sessions. Its wait ends once the rest can
  be compiled within that many seconds, and the engine compiles them while the world loads. In 20 of our benchmarks, the
  world already started with 1,300 to 3,600 of them left, and no draw waited for one afterward. A pipeline that the game
  asks for, or that is noted as slow to compile, is still waited for.
- **Engine and performance:** `COROQ_DSTORAGE_SHARE=1`, for trials: beside the game's real-time file reads, a queue of
  normal priority gets a tenth of the bytes, as the console's documentation says, instead of a hundredth. The game reads
  its textures in real time and its models at normal priority. On a PC with few storage threads, models then no longer
  wait for the end of each burst of textures, which arrive a little later. `COROQ_TURNS=COROQ_DSTORAGE_SHARE:10`
  compares both in one session. Off for everyone.
- **Engine and performance:** `COROQ_STORAGE_HELPERS=1`, for trials, now also applies to CPUs with nine to twelve
  threads, such as those with six cores, whatever their RAM. When many of the game's file reads are waiting, up to four
  low priority threads join the two that serve them, instead of two. They read at low priority but take the lock of the
  queues at normal priority, so that no thread of the game waits for one of them to get a core back.
  `COROQ_TURNS=COROQ_STORAGE_HELPERS:10` compares both in one session. Off for everyone.
- **Engine and performance:** `COROQ_ASYNC_KINDS=<mask>`, for trials with the game's asynchronous compute on: more kinds
  of work can go to its asynchronous queue. The game has a path of its own there for fifteen kinds, and already allows
  eleven of them; the mask, in hexadecimal, adds some of the other four. Off for everyone.
- **Engine and performance:** With `COROQ_ASYNC_COMPUTE=1`, the game no longer freezes when it waits for a value that
  nothing writes. After four such waits, or two seconds with nothing left to do on the GPU, no frame waits for the
  compute queue anymore until the game quits, and the log says where each queue stood (`COROQ_QUEUE_LOST_WAITS=0`:
  frames stay stuck there; `=1`: the same rule without the compute queue too).
- **Engine and performance:** `COROQ_CARD_ROOM_BY_COUNTERS=1`, off by default and still being measured, reads how much
  VRAM other programs use from Windows' own counters, which every make of GPU has. Only NVIDIA cards gave that figure:
  on the others, the engine counted on VRAM that a browser may be using.
- **Engine and performance:** `COROQ_LISTS_AS_READ=1`, off by default and still being measured. For each table of
  textures and buffers of a draw or a dispatch, the engine writes a list of where each entry is, and it wrote the whole
  table, whatever the shader reads there: in the lighting of a recorded frame of the city, 21 entries on average, 4 of
  them read. With the switch, it finds in the shader's own code which entries it takes from that list and only writes
  those. A list is added to in place when another shader reads more of the same table, and none is made for a table the
  shader reads nothing from, one in five. A small dispatch of the lighting that has such lists takes the game's thread
  1.3 to 1.6 microseconds less, out of 4. With the switch on, `COROQ_TURNS=COROQ_LISTS_AS_READ:2f` compares both in one
  session.
- **Engine and performance:** `COROQ_CONSTANTS_ON_256=1`, off by default and still being measured. A PC's graphics card
  only reads the numbers a shader works with in place when they start on a multiple of 256 bytes; the console's is
  content with less. Where the game asks for less, the engine copies them for the card, several thousand times per
  frame. With the switch, twelve more places in the game ask for 256 bytes. Twice a minute, the log now says how many
  were copied per frame and where in the game's memory they were.
- **Engine and performance:** `COROQ_DRIVER_TRAINING=forget`, off by default and still being measured. A graphics driver
  watches the game's shaders while they run and compiles some of them again on the CPU. With DLSS, Ray Reconstruction,
  DLSS 5 and frame generation on together, NVIDIA's never finished on our PC: in twelve runs of our benchmark in one
  day, an hour of play in all, it spent 3 to 4 CPU cores on it from start to finish, nearly always on shaders it had
  already compiled again before. With the switch, Direct3D tells the driver every second to forget what it measured,
  while the world is drawn. The log's "driver work" line says how much of the CPU the driver still takes.
- **Engine and performance:** `COROQ_ASYNC_LENT=1`, off by default and still being measured. The game can hand the GPU
  part of a frame as separate compute work, alongside the drawing: the ray tracing structures, the particles, the ocean,
  some of the lighting. That was off with Coroq's 6 to 8 recording threads: the game has room for twelve recording
  contexts, and gives two to each of its threads. With the switch, each thread keeps one, and those left over, three
  with 8 threads, are lent to the tasks that use them. One is always kept for the first task in the game's order, so no
  task waits forever. A mask such as `0x40`, the ray tracing structures, allows only these kinds of work.
  `COROQ_ASYNC_COMPUTE=1` and `COROQ_QUEUE_WAIT_GPU=1` send them to a Direct3D compute queue; otherwise a second
  graphics queue takes them. The log says how often a task waited for a context, and for how long.
  `COROQ_TURNS=COROQ_ASYNC_LENT:5` compares both in one session.
- **Engine and performance:** `COROQ_READS_LEAVE_FIRST=auto`, off by default and still to be measured. The game reads
  its archives all along the road, several gigabytes a minute, and Windows keeps a copy of what was read in free RAM. On
  a PC with 16 GB, RAM is short, and these copies pushed out the pages of the game that Windows had set aside: the game
  then waited for the drive to get them back. With the switch, on PCs with less than 24 GB, these copies are the first
  to go when Windows needs room, before anything of the game. `COROQ_READS_LEAVE_FIRST=1` does it on every PC.
- **Engine and performance:** At night, the game cuts the lights of the city seen from afar into twenty-two pieces and
  queues them before a few small tasks that everything else waits for, so the largest task of its update starts half a
  millisecond later than it could. `COROQ_FAR_LIGHTS_LAST=1`, off by default, puts these pieces after the other tasks.
  The switch can take turns in a measured session (`COROQ_TURNS`).
- **Engine and performance:** Graphics cards without mesh shaders, such as a GeForce GTX 10 or a Radeon RX 5000, now
  draw what the game draws with them: five drawing pipelines in six, which Direct3D 12 refused on these cards. Each mesh
  shader runs as a vertex shader that finds its triangle again, and the groups are drawn as instances. At startup, the
  log says which way the card takes and why (`COROQ_MESH_EMULATION`: 0 for none, as before; `force` on any card, to
  compare; the 16-digit names of a few shaders, to draw only these this way, on any card), and names each shader that
  has no such form. No real card without mesh shaders has run it yet: neither the image nor the speed is known there.
- **Engine and performance:** Graphics cards that give no barycentric weights to pixel shaders, such as an Intel Arc
  A380 or A750, now draw everything that reads them: wire fences, foliage, clothes, car paint. Direct3D 12 refused one
  drawing pipeline in seven there, which left holes in the image. At startup, the log says which way the card takes and
  why (`COROQ_BARYCENTRICS_FALLBACK`: 0 for none, as before; `force` on any card, to compare).
- **Engine and performance:** `COROQ_RECORDER_PLACE=auto`, off by default and still being measured, for CPUs with two L3
  domains: the threads that record the frame go to the domain the game does not use only while the game's update is the
  last to finish, as on the road at night, and come back when the rendering is (`other`: at all times). The log says
  which of the two is late.
- **Picture:** `COROQ_JITTER_STEPS=1`, off by default and still being measured, targets the jagged edges of reflections
  in windows, on wet roads and on water. At half size, the game traces one point in four of its reflections in each
  frame, and shifts its view by a fraction of a point from one frame to the next so that the rays fall elsewhere. With
  its own steps, a point gets nearly the same column of rays each time, and nothing that comes after can smooth that
  out. With these, the rays spread over the whole point, and the GPU has no more work to do.
  `COROQ_TURNS=COROQ_JITTER_STEPS:10` compares both within one session.
- **Picture:** `COROQ_SUN_SHADOW_FULL=1`, off by default and still being measured. At night, in most rooms and while the
  sun is low, the game draws the shadows of the sun or the moon on a map at half its size: one of its points is then
  twice as wide on the ground, and shadows lose their edges from one frame to the next. With the switch, the map stays
  whole for those who chose High or Ultra sun shadows. It takes no more VRAM, as the game always holds both maps.
  `COROQ_TURNS=COROQ_SUN_SHADOW_FULL:7` compares both in one session.
- **Picture:** `COROQ_SUN_SHADOW_MAP=3072`, off by default and still being measured, for those who chose High sun
  shadows. The game draws them on a map of 2048 by 8192 points, a quarter of it for each slice of distance. With the
  switch, the map is 3072 by 12288: each point is a third narrower on the ground, near and far, by day and by night. By
  calculation, it takes 70 to 190 MB more VRAM, the most with the finest shadows of leaves and smoke: it is not meant
  for a 6 GB card. It is read once, when the game starts.
- **Picture:** `COROQ_SUN_SHADOW_SPLIT=0.83`, off by default and still being measured, for High and Ultra sun shadows.
  The game cuts the distance into four slices, each with a quarter of the map: the nearest and sharpest one ends a few
  meters from the camera. The number, about 0.9 in the game, says how strongly the slices are drawn toward the camera:
  with a smaller one, the first three end farther away, each a little coarser for it. Where the game follows no
  character, they end at 6, 17 and 50 meters by themselves, and at 9, 23 and 56 with 0.83. It is meant to go with a map
  of 3072 points. `COROQ_TURNS=COROQ_SUN_SHADOW_SPLIT:7` compares both in one session.
- **Picture:** `COROQ_SUN_SHADOW_EDGES=1.5`, off by default and still being measured, for High and Ultra sun shadows. On
  foot, the sharpest slice only covers two or three meters around the character: what stands to the sides, near the
  edges of the screen, gets the shadows of the second one, about five times coarser. The number, from 1 to 3, makes that
  area as many times wider, and its points with it: 1.5 with a map of 3072 points keeps them as fine as they are today.
  An area chosen by the game's scripts is kept. `COROQ_TURNS=COROQ_SUN_SHADOW_EDGES:7` compares both in one session.
- **Memory and streaming:** `COROQ_DIRECT_READS=1`, off by default, now also works on integrated graphics: the GPU reads
  the buffers of 64 KB and more that the game's CPU code fills where the game keeps them, instead of waiting for copies
  of them. On the small integrated GPU of a Ryzen, reading the game's scattered pages is 1.6 times slower than reading
  one of our buffers, so the copies stay unless a handheld shows otherwise. On cards with their own VRAM, the switch
  does what it did before. It is only for our own measurements, so leave it off when you play: while Windows opens the
  game's memory to the graphics card, a byte that the game writes there at that very moment can be lost.
- **Memory and streaming:** `COROQ_GEOMETRY_IN_PLACE=1`, off by default: when the graphics card has no room left, a
  piece of the game's geometry of 64 KB or more is read by the GPU where the game keeps it, instead of being copied once
  more into the PC's RAM. On a 6 GB card, these copies take up to half a gigabyte, by calculation. On integrated
  graphics, the switch does this for every such piece, and `COROQ_GEOMETRY_IN_PLACE=all` does it on any card. Leave this
  one off too when you play: a byte that the game writes while Windows opens its memory to the card can be lost. Another
  way to do it, which loses nothing, is being written for a later version.
- **Memory and streaming:** `COROQ_LARGE_PAGES=1`, off by default and still to be measured in the game: the memory the
  game streams its world into is taken in 64 KB pages, as the game asks for on the console, instead of 4 KB. Outside the
  game, Windows fills it four times faster the first time, and integrated graphics that share the PC's memory read
  scattered data there four times faster.
- **Upscaling and frame generation:** `COROQ_FG_FLIP_METERING=1`, off by default and still being measured, for NVIDIA
  cards with driver 570 or later: generated frames and the rendered frame they lead to join the display queue as soon as
  they are ready, and the driver is asked to space them out (`NvAPI_D3D12_SetFlipConfig`). Otherwise, a thread of the
  engine waits for the moment of each one. It still does where the driver refuses, where Windows composes the window and
  where the screen is wired to another card, as on many laptops. `2` does not tell the driver how long they last
  together. `COROQ_TURNS=COROQ_FG_FLIP_METERING:10` compares both in one session.
- **Upscaling and frame generation:** `COROQ_FG_STREAMLINE=1`, off by default and still being measured, gives an RTX 40
  or 50 the path an RTX 20 or 30 takes with DLSS frame generation, without MFG Unlocker: Streamline presents the
  generated frames and decides when each one is shown, instead of a thread of the engine. Frame generation has to be on
  when the game starts. The engine still presents by itself with Frame Warp, FSR or XeSS, on an RTX 40 set above 2x, and
  wherever Streamline refuses. The log says which of the two presents, and why.
- **Upscaling and frame generation:** `COROQ_TICK_PACE_BACK=1`, on by default with frame generation, and still being
  measured without it. Coroq's own low latency keeps some work ready ahead of the GPU. While the game loads, the GPU
  runs out of work and that lead grows, up to 20 ms. It then only shrank while the wait held the game back, which such a
  long lead no longer allows: where the CPU and the GPU take about the same time, the wait could have no effect after a
  loading screen. With the switch, the lead goes back to the one the GPU really has, plus 2 ms, once 128 updates, about
  two seconds, have gone by without a wait. Recalculated from 3,800 real frames of the game's city at 60 FPS, the
  latency is 40.5 ms instead of 43.1, for 0.3 FPS less. The log now gives the lead it aims for. With the switch on,
  `COROQ_TURNS=COROQ_TICK_PACE_BACK:5` compares both in one session, each with a lead of its own.
- **Upscaling and frame generation:** `COROQ_FG_PACER_PRIORITY=critical`, off by default and still being measured, for
  CPUs with eight cores or fewer. Coroq shows each generated frame at a time of its own, and the thread that does it had
  the priority of the threads that record the game's frames: with every core busy, it could wake up late, and the frames
  then come unevenly. This lets it go first. The log now says once a minute how many frames were shown 0.2 ms or more
  after their time, and by how much. With the switch on, `COROQ_TURNS=COROQ_FG_PACER_PRIORITY:7` compares both in one
  session.
- **Upscaling and frame generation:** `COROQ_TICK_PACE_LIMIT=1`, off by default and still being measured, for those who
  limit their frame rate. The game gets three frames ahead of the limit, and each then waits for its turn: what you did
  shows that much later. With this switch, the game starts each frame later instead, so that the GPU is done with it 1.5
  to 10 ms before its turn. By calculation, at 30 rendered FPS (60 FPS at ×2), the time from your input to the finished
  frame falls from 100 ms to about 45, and no frame is lost. In return, a long frame that the ones kept ready used to
  hide now shows. It works while low latency is on or frames are generated. With the switch on,
  `COROQ_TURNS=COROQ_TICK_PACE_LIMIT:10` compares both in one session, and the log gives the time from the start of the
  game's update to the frame's turn on each side.
- **Upscaling and frame generation:** On a Radeon RX 9000 with FSR frame generation, the frame generation row of both
  menus now says when the AMD driver can handle frame pacing itself: version 26.10.1 or later, in full screen, with VRR
  and "Allow tearing" on. Not tried on such a card yet.
- **Upscaling and frame generation:** "FSR version" now also offers "FSR 4 Light", AMD's lighter FSR 4 model: cleaner
  edges than FSR 3.1, for a smaller cost in FPS than full FSR 4. Both can now be chosen on Radeon RX 6000 and 7000 and
  on the integrated graphics of the same generations. GeForce GTX 16 and newer and Arc cards get FSR 4 Light only: the
  first time, the driver of an RTX 5080 needed 48 seconds to prepare full FSR 4. AMD's signed library contains them all
  and only hides them from the cards AMD does not list. Coroq makes the chosen one available in its own memory, and
  changes neither the file nor the driver. "Auto" stays the same: FSR 4 on Radeon RX 9000, FSR 3.1 on the others. Not
  tested in game yet on a card older than the RX 9000 (`COROQ_FSR_VERSION=4` or `4-light`).
- **Diagnostics:** The log now lists every call that Windows or the driver held for 20 ms or more while allocating or
  freeing VRAM, or while sending work to the GPU: what it was, how long it took and on which thread. When the whole GPU
  stalls, such calls end together, and the one that began first tells what stopped it.
- **Diagnostics:** When a single object takes 5 ms or more to be freed once the GPU is done with it, the log now names
  its kind and size. In one session, a batch of 851 objects took 99 ms while the GPU sat idle for 75, and nothing said
  which of them was to blame.
- **Diagnostics:** `COROQ_DEFERRED_WORKERS`, the number of threads that hand the game's draws to the graphics driver,
  can now take turns: `COROQ_TURNS=COROQ_DEFERRED_WORKERS:8f` compares the number asked for with the engine's own in one
  session.
- **Diagnostics:** `COROQ_FG_REFLEX_MARKERS=1` can now take turns: `COROQ_TURNS=COROQ_FG_REFLEX_MARKERS:10` compares
  both in one session.
- **Diagnostics:** The file written by `COROQ_FRAME_CHAIN` now has a `step` line for each of the game's systems, and for
  each piece of one of its loops, that lasts 10 microseconds or more: its thread, its function, its start and its end.
  The lines of the jobs have not changed, and only name the function that starts them.
- **Diagnostics:** `COROQ_FLIP_TIMES=<file>` writes when the screen took each frame, as NVIDIA's driver reports it,
  whoever presented it: Coroq's own queue, Streamline or the driver itself. Each line holds the number of the change,
  its time on the counter that `COROQ_PRESENT_TIMES` uses, and for how many refreshes the previous frame stayed. No
  administrator rights are needed. In a window that Windows composes, the changes are those of the whole desktop:
  measure in full screen.
- **Diagnostics:** The log now gives the exact number of draws left out of the image since its last line, and why. It
  gave an average over one second in five, rounded, so something missing from a single frame showed as zero.
- **Diagnostics:** Once a minute, the log now says how many handles, window objects and drawing objects of Windows the
  game holds, so a leak shows up in a session of several hours. In 5-minute sessions with an RTX 5080: 4,277 to 4,607
  handles, about 10 more per minute, and 140 objects of the two other kinds.
- **Diagnostics:** The log now says once when the game's main heap has been 90% full, and once more at 97%: the game
  stops when that heap has no room for what it asks for. With `COROQ_ASSET_POOL_LOG=1`, the log says every 10 seconds
  how full it is and the most it has held.
- **Diagnostics:** Once a minute, the log now compares the time that went by in the game with the real one, and gives
  the shortest and the longest frame and how many were shorter than a 60th of a second. It shows whether the game keeps
  the right speed at a high frame rate (`COROQ_CLOCK_TOLD=0`: not logged).
- **Diagnostics:** `COROQ_MEMORY_CENSUS=1` also tells how much of the game's geometry is held twice, and what the game
  still uses of its memory once all of it has been set aside.
- **Diagnostics:** `coroq-engine frame-replay --turns <SWITCH>` now tells you in one launch what an engine switch is
  worth. The recorded frames are played 44 times, with the switch on and off by turns, in an order that a slow drift of
  the GPU can't tilt. It gives the CPU and GPU times with the switch off, what the switch takes away or adds and between
  which bounds, or says that nothing is certain; `--calls` does the same for the CPU, phase by phase of the game, and
  `--passes` for the GPU, pass by pass. It then compares the frames and what the GPU holds, on against off. Up to four
  switches can take turns at once (`--turns A,B`), each on half of the loops: any switch that is on and that
  `COROQ_TURNS` can name. `--for 60` starts no other round after a minute, and `--for 0` only compares the frames; with
  `--short`, the single round is always played.
- **Diagnostics:** `coroq-engine frame-replay --unsent` records the game's command lists but sends none of them to the
  GPU: it gives the CPU time alone, also when a switch takes turns. Windows' software renderer then takes no time of its
  own, its pipelines do nothing, and the replay uses only the memory it touches.
- **Diagnostics:** `coroq-engine frame-replay` now has other threads carry out the command lists that
  `COROQ_LISTS_NOTED` names, phase by phase, as the game does, and `--calls` also gives the CPU time for each phase of
  the game. Before it begins, it asks Windows for the memory it will need, holds it until it uses it, and leaves 14 GB
  to the PC's other programs: where that isn't possible, it does not start. `COROQ_GEOMETRY_WHOLE=all` keeps the
  streamed geometry in whole buffers on Windows' software renderer too, as on a card with plenty of VRAM.
- **Diagnostics:** `COROQ_TURNS` can now turn `COROQ_LIGHTING_CORE` on and off by turns within one session, to compare
  both.
- **Diagnostics:** `COROQ_LOCK_WAITS=1` now also counts the waits for the lock of the game's file queues, separately for
  the game's own threads and for the storage threads.
- **Diagnostics:** `COROQ_TURNS=<switch>:4w` turns a switch on and off all the time, four seconds each, in a measured
  flight or not: you can then take screenshots with and without it where the player stands.
- **Diagnostics:** `COROQ_GPU_PROFILE_COUNTS=<one frame in N>`, with `COROQ_GPU_PROFILE`, also says what the draws of
  each part of a frame amount to: how many vertices and triangles, how many pixel shader runs and how many pixels are
  kept. This tells a part that costs time because of its geometry from one that computes pixels which something else
  then hides. Only one frame in N is counted, so that the others are timed as before.
- **Diagnostics:** Twice a minute, the log now says how many textures the game loaded or released in its texture jobs,
  how long that took on the render thread, and what the longest of these jobs contained.
- **Diagnostics:** On AMD and Intel cards with their own VRAM, the log now says once a minute how much of it other
  programs use, as Windows counts it. Nothing depends on it (`COROQ_CARD_ROOM_BY_COUNTERS=0`: not read).
- **Diagnostics:** The log now says how the game draws sun shadows, and each time that changes: the quality the game
  picks by itself for the hour, the place and the height of the sun, whether its map is whole or at half its size, how
  many of the four cascades have the full filter, and how wide on the ground one point of the map is in each. A
  benchmark also gives the share of each in every flight. The first 24 changes are logged, and 48 more for each of
  `COROQ_SUN_SHADOW_SPLIT` and `COROQ_SUN_SHADOW_EDGES`, whose turns are changes too; `COROQ_SUN_SHADOW_LOG=0` logs
  none.
- **Diagnostics:** `COROQ_HEAP_GUARD=1`, for tests only, looks for what damages the memory that Windows keeps for the
  graphics driver, Direct3D, the sound and the other libraries. The engine puts a mark after each block they ask for,
  checks it when the block is given back, and keeps the last blocks given back for a while. When a library writes past
  its block, writes in a block it gave back, or gives one back twice, `crashes.log` names it, along with the one that
  had asked for the block, and the game goes on. `COROQ_HEAP_WALK_EVERY=30` also checks every block every 30 seconds.
  What Windows' own checks find, in an engine started with them, is reported the same way. Until now, such damage only
  showed once Windows stopped the game (code 0xC0000374), long after it was done.
- **Diagnostics:** After Windows stops the game for damaged memory (code 0xC0000374), the next start now watches the
  memory by itself: it runs with `COROQ_HEAP_GUARD=1`, and so do the ones after it for as long as they find damage. The
  reports name the library whose memory was damaged. If the game crashes in such a session all the same, the next one
  runs without it, and a benchmark never has it (`COROQ_HEAP_GUARD=0`: never).
- **Diagnostics:** The window that follows such a crash now says that the next start watches the memory. Once that
  session is over, a notice names the library whose memory was damaged, with the report one click away.
- **Diagnostics:** On PCs with 24 GB of RAM or less, a start that watches the memory by itself now leaves out the
  engine's own blocks, to stay close to the usual speed (`COROQ_HEAP_GUARD=1`: every block).
- **Diagnostics:** The log line about a long frame now says how many pages of memory Windows brought back meanwhile,
  from the paging file or from another file, how much RAM the game holds and how much is left on the PC. Once a minute,
  a line says how many of those pages were the game's. On a PC with 16 GB of RAM, this tells a stutter that comes from a
  lack of RAM from all the others (`COROQ_PAGING_LOG=0`: neither is logged).
- **Diagnostics:** The line about a long frame now also says what the game's submissions did in that frame, stage by
  stage, on every PC. Before, only `COROQ_SUBMIT_STAGES=1` did, and it still adds the line every five seconds. The
  textures have four stages: those read, the new levels sent, the new levels shown, and the rest.
  `COROQ_SUBMIT_STAGES=0` leaves the stages out.
- **Diagnostics:** `COROQ_FG_DIRECT_TRIES=<name>,<name>...:<milliseconds>`, off by default, changes by turns what DLSS
  frame generation is told about the motion vectors and the jitter (`plain`, `repair`, `ignored`, `pixels`, `normal`,
  `opposite`, `double`, `clip`, `nojitter`, `pixeljitter`, `clipjitter`, `dilated`, `nocamera`), to compare its frames
  in one session.
- **Diagnostics:** `COROQ_FG_DIRECT_REPAIR=1` corrects the game's motion vectors before DLSS frame generation reads them
  on RTX 40 and 50 cards, as already on RTX 20 and 30, and says in the log how many were wrong. Off by default: no frame
  had a wrong one in the sessions run with it.
- **Diagnostics:** `COROQ_FG_INPUT_SNAPS=<folder>`, off by default, saves what DLSS frame generation is given (image,
  motion vectors, depth, camera) next to the frame it makes, two generations in a row each second, 40 at most
  (`COROQ_FG_INPUT_SNAPS_MS`, `COROQ_FG_INPUT_SNAPS_MAX`).
- **Diagnostics:** `COROQ_FRAME_WARP_TRACE=<file>` writes a line for each frame displayed while frames are generated:
  when it is handed to Windows, whether it is generated or one of the game's, where its own camera looks, the turn that
  Frame Warp adds, the sum of the two, and the mouse. Off by default.
- **Diagnostics:** With frame generation through Streamline, `COROQ_SHOWN_SNAPS` now keeps the frames that Streamline
  itself put in the window, including the generated one, named `window0` for the newest and `window1` for the one
  before.

### Changed

- **Launcher and in-game menu:** Every choice between names is now a drop-down list: vehicle cameras, the sprint key,
  how a controller opens the in-game menu (F10), button prompts, the position of the performance panel (F9), efficiency
  cores, the DualSense touchpad. The launcher showed one name at a time between two arrows. In the in-game menu, a list
  did open, but the row only showed the arrows. Names too long to fit side by side become a list too. Left and Right
  still change a row without opening it (`COROQ_F10_LISTS=0` in the game, `COROQ_LAUNCHER_LISTS=0` in the launcher:
  arrows, as before).
- **Launcher and in-game menu:** A switch you have not set, which leaves the choice to the game, now rests in the
  middle. It used to sit on the Off side, whatever the game did. A click turns it on first, and Left or Right turns it
  off or on.
- **Launcher and in-game menu:** The help for Upscaling now says what it does: render at a lower resolution, then
  upscale, for higher FPS. It only explained Off.
- **Launcher and in-game menu:** In French and Polish, ray tracing now has the name players use, instead of a
  word-for-word translation. The search still finds the old words.
- **Launcher and in-game menu:** The help for a setting no longer repeats its name, in all nine languages. It goes
  straight to what the setting changes.
- **Launcher and in-game menu:** The help for "RR reflection denoisers" now says that it does nothing on glass, on water
  or with full-resolution reflections, and the help for "RT denoiser tuning" says that glass and water hardly change
  with it.
- **Launcher:** Updates and repairs now download from two places that stay fast when many players download at once: the
  storage of Coroq's own site, then GitHub. The site still says which version is the latest and which SHA-256 its files
  must have, and sends the files itself when neither place has them, or when both are slow or cut off. This starts with
  the update after this one. `COROQ_UPDATE_ATTACHED=0` leaves out the storage, and `COROQ_UPDATE_MIRROR=0` GitHub.
- **Launcher:** The Play button no longer checks the prepared shaders again when nothing that check reads has changed
  since the last one, which the launcher runs after each session: the pipeline lists, the shader cache, the engine, the
  game, the graphics settings, the graphics card and its driver. After any change, they are checked as before.
  `COROQ_CHECK_ANSWER_KEPT=0` checks them at every launch. The engine's log now says how long that check took.
- **Launcher:** The Play button no longer computes the SHA-256 of the game's executable at every launch: nothing used it
  there. The executable is still read and checked as before.
- **Launcher:** On NVIDIA cards, Coroq's profile in the driver is now only read again before a launch when the driver's
  own files have changed since the last reading, which took about a quarter of a second every time. The rest of that
  check still runs at every launch (`COROQ_LAUNCHER_NVPROFILE_KEPT=0`: read at every launch, as before).
- **Launcher:** The first launch, the PC check, shader preparation, updates, error messages and the benchmark now use
  the words PC players use too, in all nine languages, such as RAM, hard drive, GPU test, warm-up lap or a graphics card
  that stopped responding.
- **Launcher:** A 10 GB GeForce RTX 3080 with Resizable BAR now gets full texture detail as its recommended setting,
  like a 12 GB card. It got one level less, like an 8 GB card. A game already set up keeps its textures.
- **Launcher:** On a PC with 32 GB of RAM, a Radeon RX 9070 or 9070 XT now gets Series X as its recommended console, not
  Series S. In the benchmarks of 16 players' PCs, its heaviest area runs at 31 FPS on Series X, where a GeForce RTX
  5070, also given Series X, gets 28. Series S adds almost nothing: 33, on 9 PCs. The other RX 9000 cards keep Series S,
  as there are not enough results. A game already set up keeps its console, and Optimize offers the change.
- **Launcher:** Graphics cards without mesh shaders, such as a GeForce GTX 10 or a Radeon RX 5000, are now accepted:
  Coroq emulates mesh shaders on them. Settings › This PC says so, and that detailed scenes are harder on the GPU and
  ray tracing stays off (`COROQ_MESH_EMULATION=0`: refused, as before).
- **Launcher:** On a PC with such a card and integrated graphics that have mesh shaders, the launcher judged the
  integrated graphics while the engine used the card. Both now use the card.
- **Performance panel:** Its texts now use the words PC players use too: shaders are compiled, memory is cached. It
  spoke of shaders that are made and of memory that is kept. Each language has one name for VRAM.
- **Engine and performance:** To choose the graphics card, the engine initialized every GPU in the PC at each launch,
  the one built into the CPU included, then the chosen one again. It now stops at the first one that can run the game,
  starting with the launcher's choice. The choice is the same, the game starts sooner on a PC with two GPUs, and the
  driver of the other one is no longer loaded alongside the game (`COROQ_RANKED_PROBES=0`: all of them, as before).
- **Engine and performance:** The graphics card that is initialized at launch to see whether it can run the game now
  stays open until the game's device is created on it. It was closed, then opened again, which took 0.2 seconds on an
  RTX 5080 (`COROQ_OPENED_CARD_HELD=0`: opened twice, as before).
- **Engine and performance:** The world no longer waits for shaders that no session ever drew and that this version has
  not compiled yet. While it loads, the game creates thousands of pipelines that nobody has drawn so far, and the engine
  prepared up to 4,096 of them before the world began. They load quickly the second time, but on a first launch after an
  update each one is a real compile: in one of our benchmarks, 813 of them took 19.9 seconds with 30 threads, where the
  world otherwise waits for less than one second. None of them was drawn, there or in 28 other benchmarks. They are now
  left to the full Shader Preparation or to their first draw, like those past that number (`COROQ_KEEP_WORLD_LOAD=all`:
  waited for, as before).
- **Engine and performance:** The searches the engine makes in the game's code at every launch now run on up to eight
  threads at once. They find the same places in the same order; on a test program with the game's file, the ones before
  the first frame take a tenth of a second instead of about a quarter. The one for the game's thread-local variables
  also looks at 32 places at a time, which takes it from 157 ms to 7.
- **Engine and performance:** The game's executable is now read, prepared and compared with the copy Windows loads while
  the graphics card initializes: about a tenth of a second of work that used to wait for it. The result, and what it
  refuses, are the same.
- **Engine and performance:** The folder of replacement shaders is now read while the game's executable loads. The game
  waited for the one, then for the other.
- **Engine and performance:** With ray tracing off, and on cards that cannot trace rays, the 1,000 shaders that shade
  what a ray hits are now left out, as no ray hits anything there. The game still started them some 900 times per frame,
  each time for nothing, and Shader Preparation compiled them all: with AMD's driver, they took 36% of the work of a
  whole preparation and half of that of its first part. The picture is the same (`COROQ_RT_ABSENT_SHADING=run`: as
  before).
- **Engine and performance:** On AMD cards, sun shadows are now computed by the game's own shader, translated. The
  engine used one of its own on every card, written for NVIDIA's compiler. The game's has less than half as many
  instructions once compiled by AMD, and half the registers. Both give the same bits on 442,000 made-up pixels, except
  where a read falls right between two texels, which is now rounded as on the console. On the integrated Radeon graphics
  of a Ryzen processor, with made-up pixels, it takes 0.20 ms instead of 0.52. Not timed on a Radeon card yet
  (`COROQ_AMD_REPLACE_EXCLUDE=a1bf269d5b19f025`: the engine's shader, as before).
- **Engine and performance:** Right before each step of its update, the game waits for a fresh reading of the
  controllers and the keyboard. That reading asked Windows about 244 keys one by one, and the update waited 0.3 ms for
  it on every frame in the game's city, 0.4 on the highway. It now only asks about the keys pressed at least once since
  launch. A separate thread watches the others, and a key it sees pressed counts as pressed even if it is up again by
  then. `COROQ_INPUT_USED_KEYS=0` goes back to asking about every key. The thread that makes that reading also goes
  ahead of the game's jobs, and the update stays awake while it is made instead of being woken after it
  (`COROQ_INPUT_AT_ONCE=0`: as before).
- **Engine and performance:** What the game records for its lighting is now only noted by its own thread, and two to
  five engine threads carry it out, several command lists at once. The frame waited for that one thread, and most of its
  time was the engine's. It takes six fast cores with two threads each: smaller CPUs record as before until it has been
  measured on them. On a CPU with two L3 domains, those threads run on the one the game does not use. The log says
  whether it is active (`COROQ_LISTS_NOTED=0`: as before, `1`: the lighting alone, on every CPU, `all`: every list of
  the game; `COROQ_LIST_TRANSLATORS`: how many threads carry the lists out; `COROQ_LIST_TRANSLATORS_ON=frame`: beside
  the game's threads).
- **Engine and performance:** On CPUs with six cores and twelve threads, the game leaves no thread idle, and the threads
  that record the frame had to wait for a place among all the others. They now go first, as they already did from 16
  threads on. Together with the lighting recorded by other threads, this takes the city from 40 to 43 FPS and the
  highway from 36 to 42, with far fewer uneven frames there. This was measured by turns in one session, on a faster CPU
  held to six cores: a player's own CPU may gain more or less (`COROQ_PHASE_BOOST=0`: as before).
- **Engine and performance:** On CPUs with twenty-four logical processors or more, the two parts of the frame that take
  longest once the lighting is handed over are now handed over too, to six threads in all. On the highway, the frame
  waited for one or the other (`COROQ_LISTS_NOTED_MORE=0`: the lighting alone, `11,69`: these two phases,
  `COROQ_TURNS=COROQ_LISTS_NOTED_MORE:2f` compares both in one session).
- **Engine and performance:** While other threads record the lighting, a command list the game resets is now opened for
  the graphics driver by the engine thread that writes its first command. The game's own thread used to do it, for about
  two hundred lists in every frame, between the pieces of work the others wait for. A list the game closes empty, about
  forty of them, is not opened at all. Frames come about 0.1 ms sooner in the city and on the highway, measured by turns
  in one session (`COROQ_LISTS_OPENED_LATE=0`: as before, `1`: also where the game records its lighting itself).
- **Engine and performance:** Where the CPU can write directly to VRAM (Resizable BAR), the game's threads that write
  what a frame draws into graphics memory at the same moment now wait for each other only when they write to the same
  128 bytes, and no longer to the same 64 KB. They made the lists of what is in view later than they could, and the
  longest parts of the recording begin with those lists. It takes six fast cores with two threads each: smaller CPUs
  keep the previous way until it has been measured on them (`COROQ_FED_HEAP_BYTES_APART=0`: as before, `1`: on every
  CPU).
- **Engine and performance:** On graphics cards with 6 or 8 GB of VRAM, the shader pipelines your latest sessions drew
  now stay ready. Once the card was 60% full, Coroq still compiled them ahead of time, then let each one go, and the
  game waited for it again at its first draw: 110 to 330 waits a minute in both sessions on a simulated 6 GB card, 30 to
  250 in three sessions of seventeen on an 8 GB one, 200 ms at most. Letting 2,300 go only gave back about 100 MB of
  VRAM. They are now only let go when the PC itself is short of memory: under 4 GB left of what Windows can promise
  (`COROQ_KEPT_PAST_CEILING=0`: from 60% on, as before).
- **Engine and performance:** Radeon RX 6000 cards with 8 GB of VRAM or less now free part of the VRAM that ray tracing
  takes. The structures that come ready-made in the game's files are made smaller once the GPU has built them, as on
  NVIDIA cards before the RTX 50. Tested on AMD graphics of the same generation, with structures of our own: those made
  smaller keep 36% of their size, and every ray still hits the same triangles. How much the game saves hasn't been
  measured yet. Other AMD cards keep them whole, and the in-game menu can change it (`COROQ_RT_COMPACT_PREBUILT=0`:
  whole, as before).
- **Engine and performance:** While other threads record the lighting (`COROQ_LISTS_NOTED`), the thirteen threads of the
  game's update now have the high priority the game asks for. The frame waits for the update again, and comes 0.3 ms
  sooner in the city and 0.2 ms sooner on the highway. When the lighting is recorded as before, that priority gains
  nothing and stays off. It also stays off with fewer than eight fast cores: with six, these threads took the place of
  those that record the frame, which came 1 to 2 ms later (`COROQ_JOB_PRIORITY=off`: as before).
- **Engine and performance:** While other threads record the lighting, up to two of the game's update threads now also
  stay awake for 50 microseconds when they run out of work, and are asked first when work comes. In the city, a thread
  is called back within that time seven times out of ten, and the update used to wait while Windows woke it. They rest
  without spinning, so this is on only with processors that can do so and have eight fast cores or more and 24 threads
  in all: AMD since the first Ryzen, Intel since the 12th generation. An eight-core processor gained nothing from it
  (`COROQ_JOB_DOOR=0`: as before; `<threads>:<microseconds>` sets both numbers).
- **Engine and performance:** On CPUs with eight cores, the thread that records a command list the GPU is about to need
  now goes ahead of all the game's threads until that list is done (`COROQ_STREAM_DEMAND_PRIORITY=1`: as before).
- **Engine and performance:** With `COROQ_LISTS_NOTED=1`, the lighting now begins first in every frame, as it does
  without it. The engine starts with the work that took longest in the frames before. The game's thread now spends 3 to
  4 ms on the lighting instead of 14, so the lighting would have been left for later, along with what the GPU waits for
  in it. `COROQ_LIGHTING_FIRST=0` gives it the place of its own time. Together with that switch,
  `COROQ_TURNS=COROQ_LIGHTING_FIRST:2f` compares both in one session.
- **Engine and performance:** With `COROQ_LISTS_NOTED`, no thread of the game waits any longer when it lets an object go
  while calls noted before still have to be carried out. The object stays where it is and ends right after them. The
  threads that record the frame waited there for 1 ms per frame on the highway, and up to 12. `COROQ_NOTED_ENDS_LATER=0`
  makes them wait again.
- **Engine and performance:** On NVIDIA cards, a small shader now checks at startup how the GPU orders the two zeros in
  a maximum and a minimum. When it does so like the console, shaders leave these operations alone; each carried three to
  six extra ones to put the zeros in order. The image is the same. A card that answers otherwise, or not at all, keeps
  them (`COROQ_NATIVE_ZERO_ORDER=0`: kept on every card; `1`: any card is checked).
- **Engine and performance:** On GPUs that work in waves of 32 lanes or fewer, as NVIDIA's and Intel's do, each group of
  the game's mesh shaders now runs in one wave that takes its vertices and triangles 32 at a time, instead of in four
  waves. What the whole group shares is computed once instead of four times, and a small group ends sooner. The image is
  the same. A GPU that works in waves of 64 lanes, as AMD's do, keeps its shaders as they were. If the driver refuses a
  pipeline built this way, it is built again as before (`COROQ_MESH_FOLD=0`: four waves, as before).
- **Engine and performance:** Fog, air and clouds are drawn by a shader of Coroq's own, which writes the same picture as
  the game's. The game's shader reads one texture, waits for it, then reads the next, some twenty times at each step
  along the view. Coroq's requests them together, reads the scene's next bank of fog while it works on the current one,
  and works out the light of mist and clouds only where there are some (`COROQ_FOG_REPLACEMENTS=0`: the game's shader,
  as before). On a GeForce RTX 5080, it takes less than half the time. AMD and Intel cards keep the game's shader: on
  the Radeon graphics of a Ryzen processor, Coroq's took 5 to 9% less time over part of the screen, but a fifth more
  over the whole of it, and it has not been timed on an Arc card (`COROQ_FOG_REPLACEMENTS=1`: Coroq's there too).
- **Picture:** With DLSS Ray Reconstruction, full-resolution reflections are sharper and brighter on polished floors
  when "RT denoiser tuning" is not Off, as in the RTX 5090 presets. The game blurred them one last time before Ray
  Reconstruction cleaned them up, and that setting dimmed the bright lights in them. In our tests, the windows of a
  house show 1.2 to 2.5 times as much detail in its tiled floors, and 1.2 to 1.6 times in its wooden one. Streets at
  night, cars and water look the same, we saw no new flicker, and GPU time does not go up. We tested it on an RTX 5080
  with that setting on Max, not with the presets themselves, which need more VRAM. `COROQ_RR_SHARP_REFLECTIONS=0`: as
  before. `=1`: also at half resolution and with that setting Off, where we saw little gain.
  `COROQ_TURNS=COROQ_RR_SHARP_REFLECTIONS:4` compares both in one session.
- **Picture:** Where lamp shadows are not ray traced, the two shaders that draw them around hair now branch by the wave
  on NVIDIA cards, as the console does and as the other two already did. The image is the same, the shaders are half as
  long, and they keep fewer values at once. What this saves on a GPU has not been measured (`COROQ_HAIR_SHADOWS_WIDE=0`:
  as before).
- **Memory and streaming:** On graphics cards whose VRAM is nearly full, the textures that nothing uses any more and
  that give way to the next one in use are now chosen from what is written beside them. Every fourth frame, the engine
  asked its table about each of them, on the thread that sends the work to the GPU: 2 to 17 ms, some 1,500 times in four
  minutes on a simulated 8 GB card. The look now stops once enough are found, and the same textures give way in the same
  order: in a session that took turns on such a card, a look took 0.95 ms instead of 4.12. The log says how long the
  looks took (`COROQ_MIP_GIVE_WAY_LEAN=0`: each asked about, as before; `COROQ_TURNS=COROQ_MIP_GIVE_WAY_LEAN:64f`
  compares both in one session).
- **Memory and streaming:** Once a second, the engine goes through the textures it keeps for later, up to 18,000 of
  them, and the game's threads that want a texture wait meanwhile. What it needs to know about each one is now stored
  beside it: 1 ms in a test with as many, instead of 7 to 12. With upscaling off, the frame after one pass in four took
  5 ms longer than its neighbors (`COROQ_MIP_SCAN_LEAN=1`: each one is looked up, as before).
- **Memory and streaming:** On PCs with more than 24 GB of RAM, a thread of its own now gives the memory the engine no
  longer uses back to Windows, once a second. Until now, whichever thread allocated or freed memory at that moment did
  it, including the one that sends the frame to the GPU, for up to 16 ms at once while a world loads
  (`COROQ_HEAP_PURGE_APART=0`: as before).
- **Memory and streaming:** The textures the game no longer needs, up to several hundred in one frame, are now released
  by a thread of the engine's own, while the game has no texture to load. The render thread did it itself, one texture
  at a time. `COROQ_MIP_RELEASE_APART=0` does it as before, and `COROQ_TURNS` can switch between the two within one
  session.
- **Memory and streaming:** On cards with 8 to 10 GB of VRAM too, the small copies of the game's memory now sit side by
  side, aligned on 256 bytes, where the card allows it. Each took 64 KB, however small: in a session played as on a 6 GB
  card, 5,900 of them take 89 MB instead of 370. Cards under 7 GB have had this since 1.4.0 (`COROQ_TIGHT_COPIES`: 1 on
  every card that can, 0 on none).
- **Memory and streaming:** The game now takes up about 2 GB less RAM than in 1.4.2: 10.3 GB instead of 12.2 in the
  city, on our PC with 64 GB. Once it has started, and before the world appears, everything but the audio leaves RAM
  once, and only what the game uses again comes back. The frame rate stays the same, and the world appears 0.2 seconds
  later on 16 cores, 0.3 on eight and 0.8 on six (`COROQ_RAM_BACK_WHILE_LOADING=0`: what the game needed to start stays
  in RAM until you quit). Where the Windows page file is on a hard disk, nothing leaves, because Windows could write to
  it while the game loads (`COROQ_RAM_BACK_ASKS_DISK=0`: it leaves all the same).
- **Memory and streaming:** The memory of the game's audio is now locked in RAM as the game fills it, by one of Coroq's
  threads. All of it, 255 to 404 MB, was taken as soon as the game asked for it, filled or not, and the game's thread
  that starts its audio waited while Windows cleared it: 0.6 to 1.6 seconds at each launch
  (`COROQ_AUDIO_RESIDENT_USED=0`: as before).
- **Memory and streaming:** On cards with 8 to 10 GB of VRAM too, the second copy of a shadow map, the one shaders
  write, now takes VRAM only while the game writes it and for 10 seconds after. As a Series X, the shadow maps of lamps
  kept 265 MB of such copies, and at most 25 of the 312 were used in a frame. Cards under 7 GB have had this since 1.4.0
  (`COROQ_TWIN_PAGES`: 1 on every card, 0 on none).
- **Memory and streaming:** When the game asks for more VRAM than the card has, Windows now moves the ray tracing
  structures and the render targets out last on every card, as it already did on cards under 7 GB. Read from the PC's
  RAM, the structures slow down every ray. From 7 GB up, they could leave as readily as the copies of the game's memory,
  which RAM holds well (`COROQ_RESIDENCY_RAYS=0`: as before).
- **Memory and streaming:** Once a texture is on the GPU, the pages it held in the game's memory now go back to Windows
  through a call that costs the game's own thread two to six times less, measured outside the game. The log says every
  30 seconds how many times it did so, for how many megabytes and in how many milliseconds (`COROQ_PAGES_RESET=0`: the
  previous call; `COROQ_TURNS=COROQ_PAGES_RESET:10w` compares both in one session).
- **Memory and streaming:** On integrated graphics that share the PC's memory (Radeon 780M, 890M and 8060S, Intel Arc
  140V, handhelds), the game's graphics heap and the buffers the CPU writes are now written once, where the GPU reads
  them. They went to one place of that memory, and the GPU then copied them to another, about 30 MB per frame in our
  benchmark (`COROQ_SHARED_MEMORY_IN_PLACE=0`: copied, as before).
- **Memory and streaming:** On graphics cards with Resizable BAR, the small buffers that the game writes itself now
  share heaps of 4 MB. Windows created each of them separately, in about 1 ms each: 130 per second on the highway, and
  60 to 250 during the long frames that follow a camera jump. In our trials over the same drive, with this on instead of
  off, frames 8 ms longer than the ones around them went from 28 or more a minute to 18, and memory releases of 20 ms or
  more from 23 or more to none. Their space comes back once the GPU is done with it, and up to four empty heaps are kept
  ready (`COROQ_OBJECT_HEAPS=0`: each on its own, as before).
- **AMD:** Four of the game's compute shaders, including the one that picks the rays of its light probes, now reach
  AMD's compiler with their branches nested inside one another. In places, up to 211 branches of several depths met at a
  single point, and the compiler copied what follows for each of them. For the light probes, the compiled shader is now
  about three times shorter on RX 6000, RX 7000 and RX 9000 cards, and takes 3 to 5 seconds to compile instead of 37 to
  106. The image is the same. What a card gains has not been measured in the game (`COROQ_NEST_JOINS=0`: as before).
- **AMD:** On RX 7000 and RX 9000 cards too, that light probe shader now computes a value that several branches need
  only once, as it did on the RX 6000. It is a quarter shorter again, and holds fewer values at once: the GPU can keep
  12 groups of its threads waiting side by side, instead of 7 or 8 (`COROQ_AMD_PLACE_VALUES=0`: as before).
- **AMD:** On RX 9000 cards, thirteen of the game's compute shaders, for its fog, its depth and its wind among others,
  now run in waves of 64 lanes, as on the console, instead of 32. AMD's compiler produces about as many instructions for
  a wave of either size, so each one serves twice as many lanes. The image is the same. `COROQ_AMD_WAVE32=1` goes back
  to 32, and `COROQ_AMD_WAVE32=64` does the same on older Radeon cards.
- **Intel:** On Arc cards, Windows no longer keeps a trace of every command of the game, nor the engine one of every
  pass, in case the card stops responding. This was on at every start, for Arc cards only. Microsoft measured that such
  traces cost a large Direct3D 12 game 2 to 5% of its FPS, and they also kept the engine's own threads from writing the
  game's command lists. If a session on an Arc card loses the card, freezes, or ends in a driver fault or without a
  report, the next starts go back to the former way by themselves, until the next version of Coroq. Not measured on an
  Arc card yet (`COROQ_ARC_DRED=1`: at every start, as before; `=0`: only in the session after a loss, as on other
  cards).
- **Intel:** On Arc B cards and the Arc 140V, a short command list now takes its own memory at once, and no longer looks
  through every list its thread has opened in the frame first. In a calculation run on our code alone, without an Arc
  card, the game's threads spend 22 ms of CPU time in the engine for each frame of the city instead of 49.
- **Intel:** On Arc cards, the memory that the driver writes command lists into now passes from one thread to another.
  Each thread used to keep all it had needed in its busiest frame, even while the others had to ask the driver for more.
  It now keeps ten blocks, and the rest goes to whichever thread opens the next list.
- **Game (controls):** SDL, the library that reads the controllers that are neither Xbox nor PlayStation ones, now
  starts while the graphics card initializes. The game waited for it at every launch, 127 to 174 ms in fifteen logs. It
  still starts when the game asks for its controllers on an RTX 20 or 30 that starts with DLSS frame generation, and
  with `COROQ_PADS_AHEAD=0`.
- **Game:** In windowed mode, each game now opens where you left its window, at the same size. It used to open in the
  center of the display every time. Leaving fullscreen with Alt+Enter or F11 also restores that position. The display is
  still the one chosen in the launcher, and the window is centered again if the size or scale of that display, or the
  Resolution setting, has changed. A window left maximized or on another display does not change the saved position
  (`COROQ_WINDOW_PLACE=0`: always centered, as before).
- **Diagnostics:** In about one session in six, the log warned that a GPU buffer had been created where a copy of the
  game's memory already stood. Nothing was wrong: that copy leaves such a buffer out. The log now only warns when a copy
  does not.
- **Diagnostics:** The two switches that try out what a lost graphics card does, `COROQ_CRASH_TEST=device-removed` and
  `COROQ_D3D12_REMOVE_AFTER_S`, no longer remove a real card's device. The engine waits for the work the GPU was given,
  then declares the card lost to itself only: the game ends as it would, with the same report, and nothing is asked of
  the driver. Only Windows' software renderer is still removed for real.

### Fixed

- **Launcher and in-game menu:** In Chinese, sentences now follow each other without a space, as Chinese is written: in
  the notices about updates, repairs, disk space and memory, the advice on the graphics card and what is said about
  frame generation.
- **Launcher and in-game menu:** Opening a group of settings with the keyboard or a controller at the end of a page now
  brings its rows into view. They opened below the edge, so only the small arrow moved.
- **Launcher and in-game menu:** In Russian and Polish, the full texture detail now agrees with the name of its row.
- **Launcher and in-game menu:** In French, a colon or a semicolon no longer starts a line in the help for Anti-Lag and
  XeLL, nor in what is said about FSR 4.
- **Launcher and in-game menu:** The two ultra modes of upscaling are now spelled the same way in English, Italian and
  Polish.
- **Launcher and in-game menu:** The warnings about VRAM under Frame generation now say 8 GB or less. On a card with 4
  or 6 GB, or on integrated graphics, they read as if it had 8 GB.
- **Launcher and in-game menu:** The choices of "Limit applies to" now say what they count: displayed FPS or rendered
  FPS. They only said "Displayed" and "Rendered". In French, they and the word beside the FPS in the performance panel
  now agree with FPS, as the choices of the large figure do.
- **Launcher and in-game menu:** A name and its value are now written as the language does in the message about a
  repair, in the one about a configuration kept from the benchmark, in a copied benchmark and in the note about
  suspended frame generation: French had no space before the colon, and Chinese had the English one.
- **Launcher and in-game menu:** On a quality that is "Mixed", as Ray tracing quality is until you choose a level, the
  right arrow now takes the lowest level that lowers nothing, and the left arrow the highest one that raises nothing.
  The right arrow took "Low".
- **Launcher and in-game menu:** Water quality and Volumetrics quality now say "Default" when the game itself picks a
  level above the ones they list, as it does on Series X. The in-game menu showed a bare "4", and the launcher nothing.
- **Launcher:** In a small window, a long note beside a button now takes the full width of its card, with the button
  under it. The one about the antivirus ran over eight lines, one or two words each.
- **Launcher:** In Chinese, the lines that say where a benchmark stopped now read as one sentence, and the names in a
  list are separated the Chinese way.
- **Launcher:** When the release page is in high demand, "Check now" now says so, and when the launcher will try again.
  It said that the server had a problem of its own. The launcher waits as long as the page asks it to, and no longer
  downloads the full update because the small one was refused that way.
- **Launcher:** On a slow or unstable connection, an interrupted update now resumes by itself a few seconds later. It
  waited for the next check, up to ten minutes, and one you had started yourself stopped there.
- **Launcher:** When the release server does not answer, the launcher now keeps asking for the small update for about an
  hour before it downloads the full one, and keeps what it already received. Two failures in a row were enough to
  download everything.
- **Launcher:** The time left for an update now follows the speed of the last minute. After a fast start, it stayed far
  too short.
- **Launcher:** The message shown once a game is added to Steam no longer ends with "(1 account(s))". It only gives the
  number of accounts when there are several.
- **Launcher:** In English, the help for the benchmark's "Warm-up lap" option, previously called "Lap first", no longer
  repeats its name.
- **Launcher:** The title of the crash message no longer ends with a period, like the other titles.
- **Launcher:** Before the first benchmark, a 16 GB Radeon RX 9060 XT no longer gets a sharper upscaling mode than the
  faster RX 9070. The launcher did not know that card, nor the Arc A580, and took them for any card with as much VRAM.
  Both now have an estimate of their own. Your first benchmark replaces it, as before.
- **Launcher:** Before the first benchmark, the FPS estimate for smaller cards no longer promises twice what they can
  do. A card the launcher did not know got the figure for its VRAM: at 1080p, 23 FPS for a GeForce GTX 1650, a Radeon
  780M or an Arc A310, more than for a GTX 1660. Laptop cards named with an M or an S were not known either, and an Arc
  A770M got a sharper mode than an Arc A770. They now have figures of their own, as do the GTX 1070 and 1080, the RTX
  2050, 4050 and 5050, the Radeon RX 5500, 6400 and 6500, and all integrated graphics; those of the GTX 1060, GTX 1660
  and RX 5700 were too high. All come from public rankings, next to cards that players measured. Your first benchmark
  replaces them, as before.
- **Launcher:** Before the first benchmark, the recommended settings now follow what players measured on the same card.
  At 1440p, a Radeon RX 9070 or 7800 XT and a GeForce RTX 5070 get Quality: they hold 30 FPS with it, and gained nothing
  in Performance, which they were given. A GeForce RTX 3090, 3070 or 2060 is no longer promised far more FPS than
  players get.
- **Launcher:** Integrated graphics, such as a Radeon 780M or 8060S, now always get Series S. On a PC that sets aside 12
  GB or more of its RAM for them, they got Series X and 60 FPS, like a graphics card with as much VRAM.
  `coroq-cli recommend` now gives "integrated graphics" as the reason, not "0 GB card".
- **Launcher:** Before the first benchmark, the line under Frame generation about too few rendered frames now depends on
  the card itself, not on its VRAM: with 16 GB there was none, even for a Radeon RX 9060 XT or an Arc A770, which are
  estimated under 30 FPS without it.
- **Launcher:** Hardware-accelerated GPU scheduling is now only requested on GeForce RTX cards, the ones whose DLSS
  generates frames. While it was off, a GeForce GTX, a Radeon or an Arc was told to turn it on and restart the PC, for a
  frame generation these cards do not have.
- **Launcher:** Without Resizable BAR, the advice now only names what the launcher lowers for that card: streaming
  memory, texture detail or both. It named both on every card, even where it lowers nothing: with 4 to 6 GB of VRAM, and
  in Series S with 16 GB.
- **Launcher:** The game now opens on the display you chose, even after Windows changes its number: when a display is
  unplugged or turned off, a cable moves to another port or a graphics driver is installed. Coroq only remembered the
  number, so the game could open on another display. It now remembers the display itself, and looks for the same model
  if the port has changed. If that display is not connected, the Display setting says so and the game opens on the
  primary one. A display chosen in an earlier version is recognized from the next launch on (`COROQ_SCREEN_IDENTITY=0`:
  by number only, as before).
- **Launcher:** With two or more displays, the Display list now shows the name of each one, usually its brand and model,
  and "Built-in display" for a laptop's own screen. Most of them were called "Generic PnP Monitor", as in Windows.
- **Launcher:** On first launch, the page about your PC no longer names a console version or a preset for a graphics
  card that cannot run the games: they stood right under the reason why it cannot. For a chip such as the Radeon 780M,
  it now says integrated graphics instead of 1 GiB of VRAM.
- **Launcher:** In English, the request shown when an AI agent asks for a benchmark now says how many runs it wants. It
  said "Games: 3" under the name of a single game.
- **Launcher:** The menu of Coroq's icon next to the clock now looks like the rest of the launcher. It looked like an
  old Windows menu.
- **Launcher:** The help for Resolution now calls its two sizes "Internal resolution" and "Output resolution". It
  borrowed the words used for FPS: in Chinese, it said "rendered frame rate" of 1280 × 720.
- **Launcher:** On GeForce cards, the results of a benchmark now name the low latency that was at work, as the
  performance panel (F9) does: Coroq without a frame rate limit or while Coroq generates frames, and Intel XeLL while
  XeSS does. They named Reflex every time, and two runs compared side by side did not say that it had changed.
- **Launcher:** The launcher did not open when another program was using its settings at that very moment. It now tries
  again for two seconds.
- **Launcher:** Started a second time while it was still opening, the launcher said that it was already open. The first
  one now comes to the front, and one that was closing is waited for.
- **Launcher:** The import from Kelvaroq skipped every save as soon as Coroq had one of its own, and said that the saves
  had been copied. Each save is now copied separately. One that Coroq already has under the same name stays as it is,
  and the launcher says how many were skipped.
- **Launcher:** One damaged save in another program's folder, or in a folder you choose, no longer blocks the import of
  the good ones. They are imported, and the launcher names the one it left out. When the last version of a save was cut
  short, the one before it is imported, which is the one the game reads.
- **Launcher:** Saves that another program stored without the game's ID are now imported where the game reads them. Once
  the game had been played in Coroq, the launcher said that they were imported, and the game never showed them. A save
  made of loose files can now also be imported before the game is first launched.
- **Launcher:** Saves from another program that are further in the story than yours are now offered on the game's page
  and in its Saves tab, even when a game started here since is newer. They were left out with no message. The launcher
  shows the progress and the date on both sides, and lets you keep the newer saves or import them all. Yours are backed
  up first.
- **Launcher:** The question asked before an import now names your save that would be replaced. It named the one being
  imported.
- **Launcher:** Saves now keep their own date when they are imported, restored from a copy, taken from a starting point,
  or moved with their folder. Each one took the time of that operation, and the launcher could then show an older save
  as the latest one.
- **Launcher:** Saves left on your PC are now found in more places: a `Coroq-data` or `Kelvaroq-data` folder on any
  drive, as after reinstalling Windows, the folder and the profiles still named in Kelvaroq's settings or in damaged
  Coroq settings, one folder deeper on each drive, and removable drives. A folder with thousands of others no longer
  ends the search before the next drive.
- **Launcher:** Saves in a folder synced by OneDrive are now listed, copied and imported, whether it is the folder in
  use or another program's on a synced desktop. The launcher took them for links and left them out.
- **Launcher:** When the drive that holds your saves is not connected, the launcher now says which one, and no longer
  fails to open when the shaders are on it too. Saves in the launcher's own folder, as after unzipping it there, no
  longer need a file edited by hand. In both cases, another folder is suggested, and the saves of the previous one are
  offered for import as soon as it can be read.
- **Launcher:** When Coroq is extracted in `%LOCALAPPDATA%\Coroq`, the folder that holds its saves, the launcher cannot
  open: it now says to move the program to another folder, where it will find them again. It used to ask you to edit a
  file by hand.
- **Launcher:** Where the game has not saved yet, its page now says when no saves were found elsewhere on your PC, with
  a button to choose their folder. For a folder without any, the launcher now says which one to choose.
- **Launcher:** Updating, or going back to an earlier version, no longer fails when an antivirus or a backup program
  briefly locks the file that tracks the update. The launcher gave up on that file after 0.8 seconds and said that the
  update was not installed. At the wrong moment, the update was even undone 90 seconds later. It now retries for ten
  seconds, as for its other files. This takes effect with the update after this version.
- **Launcher:** When another program is using a file, such as a save to import, the launcher now says to close that
  program and try again. It only showed Windows' own message.
- **Launcher:** With less than 8 GB of VRAM, the PC check now says what to expect: simpler textures and lower FPS in
  cities. It asked you to choose the Performance preset, above a line that says games start with it. Where the settings
  need more VRAM than such a card has, the launcher now names those that need the least, and no longer says that nothing
  is left to reduce.
- **Launcher:** When the Windows paging file is turned off or limited and memory may run out, the launcher now says so
  before the game starts, with a button that restores the system managed size. It only did so for a paging file with a
  fixed size.
- **Launcher:** With Windows' regional format set to Turkish, a crash is now explained even when the file that caused it
  has a capital I in its name, such as `XINPUT1_4.DLL`. With the Arabic or Thai format, copied and exported saves now
  have the usual year in their file names.
- **Launcher:** When Windows does not let Coroq write to a folder, such as a protected Desktop, the message now names
  the folder and says what to do. This covers reports, shortcuts and exported files.
- **Launcher:** "Add to desktop" now works when the Desktop folder no longer exists, which can happen after OneDrive is
  removed: the launcher creates the folder again and puts the shortcut in it. It used to say that another shortcut was
  already there. When the Pictures folder is gone, the launcher now shows where your screenshots will be saved.
- **Launcher:** Deleting a save or clearing the shaders no longer fails when another program, such as OneDrive or an
  antivirus, is briefly reading one of the files, and moving a folder no longer leaves part of the old one behind. The
  launcher now keeps trying for up to 0.8 seconds.
- **Launcher:** In a OneDrive folder, deleting a save or clearing the shaders no longer fails with "The directory is not
  empty", and moving a folder no longer leaves part of the old one behind. It happened when a program, even the launcher
  itself, had the folder open while OneDrive was syncing it.
- **Launcher:** Screenshots and in-game phone photos no longer go missing from the launcher when a program had their
  folder open while OneDrive was syncing it. Another program's saves are now found in such a folder too.
- **Launcher:** Shader preparation now stops before the drive is full. With less than 1 GB left, the launcher names the
  drive and keeps the shaders already prepared. It used to fill the drive, then go on to the end without saving anything
  more (`COROQ_PREP_ROOM=0`: as before).
- **Launcher:** Excluding the shader cache from the antivirus now works when the folder's path contains an apostrophe or
  an `&`, such as `D:\L'été & co`. The launcher said that Windows Defender did not accept the exclusion, without ever
  asking for it.
- **Launcher:** When Windows refuses to start one of Coroq's programs, the message now says why and what to do: Smart
  App Control, which refuses programs that are not signed, an antivirus, or a file set to run as administrator. When
  only the engine was refused, the launcher said that the game had stopped unexpectedly.
- **Launcher:** The messages shown before the launcher opens, such as the one about a missing `coroq-desktop.exe`, and
  those of `coroq-cli play` are now in your language. They were in French on every PC.
- **Launcher:** When `Coroq.exe` is opened from inside the ZIP file, the message now says to extract the whole ZIP
  first. It blamed an antivirus.
- **Launcher:** When the AMD Software overlay crashes the game, the message now names it and says to turn it off. It
  used to blame the graphics driver. Crashes in the overlays of Nahimic, Epic Games, the EA app, ASUS GPU Tweak III,
  Special K, Bandicam, Fraps and Dxtory, which had no explanation, are now named the same way.
- **Launcher:** Coroq now opens on a PC whose Windows user folder was moved to another drive with a junction or a
  symbolic link. It used to stop at a message about its settings folder. Updates now also install when such a link leads
  to the user folder or to Coroq's own folder. They used to be refused, and still are with `COROQ_FOLDER_REFUSAL_FIX=0`.
- **Launcher:** `coroq-cli recommend` no longer advises 30 or 60 FPS to a player without a limit, or with a limit of
  120. Its `--apply` changed nothing there, and an agent that wrote the advice in the settings itself held the game at
  that frame rate. It is now only given where it has an effect: with a limit of 60 or 40, or with the game's own.
- **Launcher:** When the drive of the paging file, usually C:, is almost full, the launcher now says how many GB to free
  up, with a button that opens Windows' Storage page: before Play, in Settings › This PC, and after the game has run out
  of memory. When the paging file can't grow enough on that drive, it explains how to add one on another drive. Settings
  showed the memory for the game in green, "managed by Windows", and the game could still run out of it
  (`COROQ_PAGEFILE_DISK=0`: as before).
- **Launcher:** When the graphics driver is missing, the launcher now says to check it, whatever the language of
  Windows. Windows then calls the card "Microsoft Basic Display Adapter", a name it translates. The launcher only knew
  the English one: in other languages, it said that a newer card was needed.
- **Launcher:** The game now starts when Windows runs Coroq in compatibility mode. With "Windows 8" or "Windows 7"
  chosen in the Compatibility tab of Coroq.exe's properties, the engine believed it was running on that version, asked
  for the latest Windows updates and stopped. The launcher no longer passes this mode on to the game, and the engine
  reads the true version of Windows (`COROQ_COMPAT_LAYER=0`: as before).
- **Launcher:** When Windows restarts the graphics driver while you play, the launcher no longer shows an error instead
  of its page. The frame of its window could not be drawn for a moment, and nothing else was wrong.
- **Launcher and Setup:** The shadow of an open list and of the notes shown on hover is now complete. On a light
  background, a straight edge cut it off.
- **Launcher and Setup:** The filled part of a progress bar now ends round, like its left end and the bars of the
  performance panel (F9). It was cut straight.
- **Launcher and Setup:** The notes shown on hover now use the same font as the rest. They used Windows' own.
- **Launcher and Setup:** Right-clicking in a text field now opens a menu in the language and the look of Coroq, with
  Select all. It had the words and the look of Windows, and Escape also closed the dialog behind it.
- **Launcher and Setup:** After a repair or an update that failed, the text and its button now lead to the repository's
  release page, where Coroq is downloaded. They led to coroq.app, which has no download.
- **Launcher and Setup:** Coroq now installs, prepares its shaders and starts when Windows' temporary folder can't be
  used, because its drive is gone (a RAM disk or an external drive, for example) or because Coroq can't write to it.
  Coroq then uses Windows' default folder, `AppData\Local\Temp`, and leaves your setting as it is
  (`COROQ_TEMP_FALLBACK=0`: as before).
- **In-game menu:** With the Keyboard keys group selected, Delete on the keyboard or Y on a controller now resets the
  keys shown there, as in the other groups. It did nothing before.
- **In-game menu:** In Chinese, the controls page now shows the names of the keys and of the controller's buttons, and a
  number shows its unit, as in 1000 nits. Question marks stood in their place.
- **In-game menu:** Names in any alphabet are now shown: an audio device, a preset you saved, a key of your keyboard
  such as Ğ. Question marks stood in place of the letters the menu did not have, and the ß key was named SS.
- **In-game menu:** On a row left to the game ("Default"), the left arrow is now gray and does nothing, as in the
  launcher. One press jumped to the highest value, such as "Ultra" shadows. An arrow is also gray when your card offers
  nothing more on its side, as at ×2 with FSR on an AMD card.
- **Performance panel and in-game menu:** In Chinese, titles and group names are now bold, as in the other languages.
  They had the same weight as the rows, so a group did not stand out from its settings.
- **Performance panel and in-game menu:** Small letters are now evenly spaced, as in the launcher. Each was moved to the
  nearest whole pixel, up to half a pixel from its place, so some words nearly touched. Light text is now as thick as in
  the launcher, on HDR screens too: it was thinner, and some of its letters looked dimmer than others.
- **Performance panel and in-game menu:** The VRAM that F9, F10 and the on-screen notices no longer use is now freed by
  a thread of its own, not by the one that presents frames (`COROQ_OVERLAY_MEMORY_BACK=0`: as before). When drawing one
  of them holds a frame for 20 ms or more, the log now says at which step.
- **Performance panel and in-game menu:** Opening the in-game menu (F10) while the game loads no longer fills VRAM. The
  blurred background of each frame takes some of it, 7 MB at 1080p and 13 MB at 1440p, which only came back once the
  game had closed all its command lists, and it leaves some open for many seconds while it loads: in one session, 5 GB
  had piled up when the world appeared. All of it was then freed at once, two seconds after the menu was closed, which
  froze the game for half a second. The panels now take the memory of a few frames, whatever the game does
  (`COROQ_OVERLAY_RING=0`: as before).
- **Performance panel:** In Russian, the units of times, clock speeds and power are now in Russian, as in the launcher.
- **Performance panel:** During a benchmark, the performance panel now names each place in your language, as the results
  do. It gave the names of the default route, in English, for every route.
- **Performance panel:** The last line, which the launcher's Live view shows too, now says "low latency" when Coroq's
  own is at work, as it is with frame generation. It said "Coroq" a second time. A CPU with integrated graphics is now
  named without them: the line already names the graphics card.
- **Performance panel:** "Stutters", previously "Hitches", now only counts the frames that take twice as long as the
  ones around them, and at least 8 ms longer. After a loading screen, which runs far faster than the game, the panel
  counted every frame of the game as one for up to half a minute, 300 to 500 of them beside a flat graph.
- **Engine and performance:** While it loads, the game could freeze on a shader that the engine had noted as slow to
  compile: once as many compilations ran as the PC's memory allows, that shader kept its place behind hundreds the game
  had not asked for yet. A shader the game waits for is now compiled next, while you play too. In a replay of the start,
  the game waits 0 to 1.5 seconds less on a common PC with 32 GB of RAM, more so with a slower CPU, and several seconds
  less where memory is nearly full (`COROQ_SLOW_ASKED_FIRST=0`: at its place, as before).
- **Engine and performance:** Barriers that follow each other are now recorded in one call wherever they fall. Command
  lists are recorded in packets of 256 commands, and two barriers on either side of the end of a packet stayed two: the
  GPU waited twice there.
- **Engine and performance:** The index that finds which of the game's views a write touches now has twice the room.
  Past 262,144 entries, the engine gave it up for the rest of the session, and each frame then went through every view,
  about 5 ms at that number. The most seen so far is 157,297, in a 15-minute session. The log now says when it is given
  up (`COROQ_HEAP_WATCH_REFS=262144`: as before).
- **Engine and performance:** At the end of loading, while Coroq's loading screen waits for the world to be ready to
  show, its animation no longer stutters. It looks at one frame in eight of the game behind it, and the engine then
  stood still until the GPU had finished everything: that frame took 42 to 56 ms instead of 24, for up to 12 seconds in
  one of our sessions. A thread of its own now reads the frame once the GPU has written it. The loading screen follows
  the same rules, two or three frames later at most (`COROQ_CURTAIN_LOOK_LATER=0`: read at once, as before).
- **Engine and performance:** A texture that the game releases, and whose contents the engine keeps, no longer gets a
  barrier. That barrier waited for nothing and changed nothing, some 250 times per frame, and Direct3D's debug layer
  reported an error each time such a texture was reused in the same submission. The picture is the same
  (`COROQ_DROP_IDLE_BARRIERS=0`: as before).
- **Engine and performance:** With the game's second queue on a Direct3D compute queue (`COROQ_ASYNC_COMPUTE=1`, off by
  default), a texture is now where the game says it is. The game lends some of them to that queue, the depth of every
  frame first, by noting that they are ready for it, without a barrier: on the console, a texture read by a draw and one
  read by a compute shader are the same thing. On a PC they are not, and Direct3D's debug layer reported an error in
  every frame. The texture is now moved there ahead of the command list that says so, or the list's own barrier starts
  from the right place (`COROQ_ANNOUNCED_LAYOUTS=0`: as before). Nothing changes without that queue.
- **Engine and performance:** In the session that follows a graphics driver failure, VRAM that is no longer used is now
  freed sooner. There, the engine writes marks in the game's command lists, to say what the GPU was doing if its driver
  stops; on Intel Arc cards, it did so at every start. A list that the game closed empty then held these marks, passed
  for a list in use, and held back everything the engine released after it: textures, memory, descriptors, ray tracing
  structures. Two test sessions with the marks had 436 and 505 such lists at the first count, against 4 in the sessions
  without them (`COROQ_LIST_FENCE_MARKS=0`: as before).
- **Engine and performance:** With the RTX 5090 DLAA preset (`5090-dlaa`), which shows the world four times as far as
  the console does, the game could stop by itself after a few minutes. Two pools of fixed size, where it keeps the parts
  of the world it has asked for, were full. They are now up to four times larger, and so is the third one that goes with
  them, for at most 12 MB of RAM and no VRAM (`COROQ_ASSET_POOL_ROOM=0`: the game's sizes). If one is full all the same,
  what the game asks for then is missing until it asks for it again (`COROQ_ASSET_POOL_FULL=0`: the game stops). The log
  says once when one of them is 90% full; with `COROQ_ASSET_POOL_LOG=1`, it says every 10 seconds how full they are.
- **Picture:** With ray tracing off, and on cards that can't do it, the light of the sky is back outdoors. In the shade,
  streets were almost black at noon, about ten times darker than with ray tracing: a dim uniform light replaced all of
  the game's indirect light. The game's own light now stays outdoors, day and night, and the uniform one only fills what
  it leaves darker. Rooms keep the uniform light they had: without ray tracing, the game leaves most of a room black and
  makes some of its objects as bright as under the open sky (`COROQ_RT_ABSENT_LIGHT_OWN=0`: as before).
- **Picture:** With Local shadow quality on Low, three shaders write a value in the memory their group shares and read
  it back with nothing between the two. On NVIDIA and AMD cards, the driver may move the read before the write, and a
  lamp's shadow could then come out as hard, flickering squares. The write now comes first on every card, as it already
  did on Intel ones (`COROQ_LAMP_SHADOW_FENCE=0`: as before).
- **Picture:** Lamp shadows that are not ray traced are drawn in tiles of 8 by 8 pixels, and on NVIDIA cards the two
  halves of a tile wait for each other. Where the image ends inside a tile, the half entirely outside it went through an
  old list of lamps, and the two no longer met, which Direct3D leaves undefined. They now share the list. This affected
  images whose height is 1 to 4 lines past a multiple of 8, such as 1600x900 and 1680x1050; no wrong image was ever seen
  (`COROQ_LIGHT_WORDS_SHARED=0`: as before).
- **Picture:** Sun shadows are computed in tiles of 16 by 16 pixels, each made of four bands that wait for one another
  on NVIDIA and Intel cards. A band with nothing to do skipped some of its waits. The bands then met at the wrong
  places, and a tile could forget that it holds pixels of the nearer of two depth layers, which can leave their shadow
  out, in squares of 16 pixels, at the top of a shape. With made-up depths on a GeForce RTX 5080, 7% of the tiles that
  hold such pixels were wrong, and none are now. One shallow water shader had the same fault (`COROQ_EVEN_WAITS=0`: as
  before).
- **Picture:** Eleven compute shaders wait for what they have written to arrive before they go on, and that wait was
  left out. One of them adds up how much detail the water needs, in five steps that each read what the previous one
  wrote, and six count the batches of distant scenery. A GPU that reads too early there would count wrong. No wrong
  image was ever seen. The wait is now kept on every card (`COROQ_STORE_WAITS=0`: as before).
- **Picture:** Two shaders sort very distant scenery by level of detail and mark the end of each list. On NVIDIA and
  Intel cards, the group that does it runs in two halves with nothing between them there. When the first half is ahead,
  the second reads a count already replaced by a smaller one, and puts its marks on objects instead of after them: up to
  16 objects of a level are missing for one frame. No wrong image was ever seen. The two halves now wait for each other
  (`COROQ_HALVES_MEET=0`: as before).
- **Picture:** At night, headlights could draw rings on concrete roads, and the rings moved with the car. With DLAA or
  an upscaler, the game asks for its textures at least one level of detail sharper than their size in the image. Seen at
  a low angle, the grooves of the concrete break up there, in the relief that the light falls on. The relief of this
  concrete is now read at its own level. Its color, its stains and every other texture keep the sharpness chosen in the
  settings (`COROQ_ROAD_RELIEF=0`: as before).
- **Picture:** Ray-traced lamp shadows are drawn in tiles of 8 by 8 pixels, and each tile keeps a few marks from one
  frame to the next. Part of a tile could erase them before the rest had read them. The two parts then drew the shadow
  in two ways, and squares could flicker at its edge. The marks are now written once, after the whole tile has read
  them. On Intel cards, each quarter of a tile also made one decision alone; the whole tile now makes it together.
- **Memory and streaming:** On cards with 12 GB of VRAM or more and Resizable BAR, the game could freeze for 40 to 100
  ms while driving, when what the CPU writes for the GPU needed another heap of 128 MB: Windows held the whole GPU while
  allocating it. The engine now takes seven of these heaps at launch, as many as a few minutes on the highway ended up
  needing. It was meant to take four, and took none: the game was making its first one at that moment, and the thread
  that makes the others gave up instead of waiting for its turn. On the other cards, that thread now makes the four.
  `COROQ_UPLOAD_HEAPS_STOCK=4` gives four on every card, `0` none in advance.
- **Memory and streaming:** When Windows can no longer give programs the memory they ask for, Coroq gives back what it
  can do without, but Windows' heap kept nearly all the pages it no longer used. It now releases them: 72 of 116 MB in a
  trial, none before (`COROQ_HEAP_FREE_PAGES=0`: as before).
- **Memory and streaming:** On a PC with little memory left to promise, Coroq gives memory back once every five or ten
  seconds. Whatever the game asks for in the meantime waits: a small block, a texture, streamed memory. The thread that
  gives memory back came after all the others, so a busy CPU could leave it halfway: in a test outside the game, on four
  busy CPU threads, it held Windows' heap for up to 0.8 seconds. It now goes first until it is done, and holds that heap
  for 11 ms at most (`COROQ_GIVE_BACK_HURRY=0`: as before).
- **Memory and streaming:** On a PC with little memory left to promise, giving memory back brought hardly anything after
  the first time: 80 MB half the time in five of our sessions, which the game took again before the next. After a time
  that gave back less than 256 MB, Coroq now waits a minute instead of ten seconds, unless Windows is about to refuse
  memory (`COROQ_GIVE_BACK_RESTS=0`: as before).
- **Memory and streaming:** Views of 12-byte elements in the game's graphics heap now share two buffers that span the
  whole heap. The engine created one more for nearly every 64 KB of the heap where such a view starts, kept them for the
  session and looked through all of them for each view (`COROQ_FED_GRIDS_SHARED=0`: as before).
- **Memory and streaming:** The thread that looks after memory once a second ran after all the others, although at times
  it holds something a frame is waiting for. A busy CPU could set it aside right then: 0.1 ms of its work took up to
  0.28 seconds in a test with twelve logical processors. It now runs at normal priority, and takes 0.3 ms at most in the
  same test (`COROQ_MEMORY_WATCH_PACE=0`: as before).
- **Memory and streaming:** Coroq creates graphics memory ahead of the game, so that the game does not wait while the
  GPU prepares some. The threads that do it ran after all the others: in a test with twelve and sixteen busy logical
  processors, a piece that takes 6 ms was ready after about 57 ms half the time, and after 0.2 to 1.5 seconds at worst.
  They now run at normal priority, and the piece is ready in 12 ms at most in the same test (`COROQ_HEAP_AHEAD_PACE=0`:
  as before).
- **Memory and streaming:** The threads that copy the game's buffers ahead of the draws now also run at normal priority.
  In a test with twelve busy logical processors, 1,434 of 9,000 copies were not there when the draw needed them, so it
  made them itself; now 29 are missing. The draw waited 16 ms or more ten times, and now once
  (`COROQ_BUFFER_AHEAD_PACE=0`: as before).
- **Memory and streaming:** The engine kept a small buffer for each place where the game ever asked for the size of a
  ray tracing structure, for the whole session. Past 256 of them, it now lets go of those that nothing has asked for in
  more than 600 frames (`COROQ_RT_SIZES_LET_GO=0`: all are kept, as before).
- **Memory and streaming:** Keeping the game's audio in RAM no longer pushes the rest of the game out of it. For the
  audio, the engine raises the least RAM that Windows leaves to the game, and the most it gave along with it was far
  below what the game already held. Windows then took out everything above that, in a call of up to 2.3 seconds on our
  PC, and each page came back only when the game next touched it. The most is now all the RAM of the PC, and nothing is
  taken out while you play.
- **Memory and streaming:** On CPUs with six cores or fewer, the game could hang for good while it started, before the
  world appeared. While it computes a frame, two compressed reads of its files run at once and the others are held back,
  for 50 ms at most. When the two threads kept for busy moments were the last to finish theirs, nobody came back to the
  held reads before the end of the frame, and the game's first frame waits for its files. They are now taken as soon as
  they may be, and never later than those 50 ms (`COROQ_DSTORAGE_HOLD_ENDS=0`: as before).
- **Upscaling and frame generation:** With DLSS Ray Reconstruction, `COROQ_RR_HIT_WATER=1` now gives the water the
  distance of what its reflections show. It had no effect in the game: it waited for the size of these reflections,
  which the GPU itself writes where Coroq cannot read it back. That size is now the one of the texture that holds their
  rays. It stays off by default until it has been looked at in the game.
- **Upscaling and frame generation:** In long sessions, DLSS Ray Reconstruction no longer turns itself off for good.
  When what it reads from the image is missing for some frames, DLSS Super Resolution takes over for a few seconds.
  After 20 times since launch, Ray Reconstruction stayed off until the game was restarted. Now, 3,600 frames without one
  take one off the count, and past 20 it rests for 18,000 frames, then tries again (`COROQ_RR_HAND_OVERS_BACK=0`: as
  before).
- **Upscaling and frame generation:** During a change of upscaling mode, NVIDIA's DLSS components are now created one
  right after the other. Each one waited for the GPU to finish the command list of the one before, about 15 ms in all,
  while the image was frozen (`COROQ_DLSS_IN_A_ROW=0`: as before).
- **Upscaling and frame generation:** During a change of upscaling mode, NVIDIA's DLSS components of the previous mode
  are now released once the first frame of the new one is out, where VRAM has room for both. The new frame generation
  waited for them, about 30 ms, while the image was frozen (`COROQ_OLD_PARTS_FIRST=1`: as before).
- **Upscaling and frame generation:** During a change of upscaling mode, the game's thread no longer frees DLSS's own
  textures of the previous mode, nor the buffers in which the game reads the water back from the GPU. It waited there
  for the driver, busy with NVIDIA's new components, about 50 ms while the image was frozen (`COROQ_FREES_ASIDE=0`: as
  before).
- **Upscaling and frame generation:** During a change of upscaling mode, the buffers in which the game reads the water
  back from the GPU are now created side by side in a single one. The game's thread created them one by one and waited
  for each, about 45 ms in all while the image was frozen (`COROQ_READBACKS_IN_A_ROW=0`: as before).
- **Upscaling and frame generation:** During a change of upscaling mode, NVIDIA's new DLSS components are now started as
  soon as the game begins to recreate its render targets. They were started once it recreated its upscaler, about 35 ms
  into the freeze (`COROQ_DLSS_FROM_THE_RESET=0`: as before).
- **Upscaling and frame generation:** After a change of upscaling mode, a GPU that was behind the game kept the old
  render targets longer than it needed them: each time Coroq looked at one, its wait started over, for everything sent
  to the GPU by then. A target now waits for the GPU once (`COROQ_ENDED_SLOT_WAITS_ONCE=0`: as before).
- **Upscaling and frame generation:** The game no longer freezes just after the in-game menu (F10) closes when DLSS
  frame generation was turned on in it. NVIDIA's component takes 0.2 to 0.45 seconds to create, and that only began once
  the menu was closed. It is now created as soon as the choice is applied, while the menu is still open, and along with
  the new mode when both change at once. Closing the menu without `Apply` applies the choice then, so the wait still
  happens there (`COROQ_FG_UNDER_MENU=0`: as before).
- **Upscaling and frame generation:** The game no longer crashes when the driver refuses one of FSR 4's shaders. AMD's
  library went on without it, and the game crashed at the first frame or when the mode changed. Coroq now sends nothing
  more of FSR 4 to the GPU: FSR 3.1 takes over from that same frame until you close the game, and F10 and the launcher
  say so (`COROQ_FSR4_GUARD=0`: as before; `COROQ_FSR4_BREAK=1` breaks its first shader on purpose, to try it).
- **Upscaling and frame generation:** The game no longer freezes while the driver prepares FSR 4's shaders, which can
  take several seconds the first time. It uses FSR 3.1 in the meantime, then switches to FSR 4. The same goes for a
  change of mode. On a Radeon RX 9000, FSR 4 starts as before (`COROQ_FSR4_AHEAD=0`: as before on every card).
- **Upscaling and frame generation:** With frame generation on NVIDIA cards, the screen no longer gets stuck on the same
  frame while the next ones are ready. Now and then, the GPU left the frame to display waiting for 10 to 50 ms, although
  nothing held it back. When a frame has not left 5 ms after it was sent, two other queues of the same priority now get
  one small task each, which wakes the GPU's scheduler; the game's next frame never waits for it. They get another one
  every 200 ms that the frame still stays; after a second, none for a minute (`COROQ_PRESENT_QUEUE_WAKE_REST_S=0`: none
  until the next launch). On a GeForce RTX 5080 at 1440p, with DLSS and one generated frame per rendered frame, in a
  session that kept switching it on and off, no frame stayed on the GPU for more than 8 ms with it, and ten did without
  it, for 11 to 38. The longest time the screen kept a frame fell from 56 ms to 35, for seven small tasks a minute and
  as many rendered frames. Off on AMD and Intel cards until it is measured there (`COROQ_PRESENT_QUEUE_WAKE=0`: as
  before, `1`: on every card). The log gives the time these frames stay, and `COROQ_TURNS=COROQ_PRESENT_QUEUE_WAKE:10`
  compares both in one session, without `COROQ_CARD_HELD`, whose own small tasks do the same.
- **Upscaling and frame generation:** With frame generation on NVIDIA cards, the game no longer gets stuck at 30
  rendered frames per second when the card can do 40. In one of our sessions, the driver's low latency held back each
  update of the game for 15 to 24 ms, and the GPU went without work for 6 to 10 ms per frame, from the loading screen to
  the end. Coroq's own wait now takes the driver's place here too, as it has done without frame generation since 1.4.2.
  The driver keeps its wait with a frame rate limit that holds the frames back, with V-Sync, and through Streamline or
  XeSS. `COROQ_FG_WAIT_ALONE=0` keeps both waits, as before, and `COROQ_TURNS=COROQ_FG_WAIT_ALONE:7` compares them in
  one session.
- **Upscaling and frame generation:** With frame generation, Coroq's own low latency now works again soon after a
  loading screen. It keeps some work ready ahead of the GPU, and that lead grew up to 20 ms while the game loaded,
  because the GPU then runs out of work whatever the lead. Such a long lead stopped the wait from holding anything back,
  and only shrank while it did. A long time without work now counts only when the wait held at least half of the last
  eight updates, and once 128 updates, about three seconds, have gone by without a wait, the lead goes back to the one
  the GPU really has, plus 2 ms (`COROQ_TICK_PACE_BACK=0`: it stays, as before).
- **Upscaling and frame generation:** When the engine presents what DLSS or FSR generates, nothing is generated anymore
  between two frames that are far apart: more than a tenth of a second or three times the usual interval, or a camera
  cut that the game does not report. Frames generated between the two could mix them. The rendered frame is shown at
  once instead, as was already the case after a cut the game reports (`COROQ_FG_HISTORY_BREAKS=0`: as before). The log
  counts these gaps and cuts.
- **Upscaling and frame generation:** With a 60 FPS limit, ×2 and automatic mode, frame generation no longer keeps
  turning on and off. The limit then holds the game at 30 rendered FPS, and automatic mode took that for a PC that is
  too slow: it stopped generation after 30 seconds, and brought it back 20 seconds after the game had gone above 40. A
  frame rate that the limit itself holds at 30 is now enough. Where the limit leaves the game under 30, such as 60 FPS
  at ×3, generation stops once and comes back when the limit or the multiplier allows it (`COROQ_FG_AUTO_LIMIT=0`: as
  before).
- **Upscaling and frame generation:** With "Allow tearing" off, generated frames no longer queue up in front of the
  screen. A PC that produces more of them than the screen shows could keep three waiting, as many as Windows allows: 21
  ms more latency at 144 Hz, and 50 at 60 Hz. They are now held at 99.8% of the refresh rate, so that each finds the
  screen free. Coroq's own low latency, left out there until now, works as it does with tearing allowed
  (`COROQ_FG_SYNC_LIMIT=0`: as before), and a frame that does not leave the GPU is taken care of there too, one refresh
  later (`COROQ_PRESENT_QUEUE_WAKE=0`: not). These times are calculated, not measured on a screen yet:
  `COROQ_TURNS=COROQ_FG_SYNC_LIMIT:7` compares both in one session.
- **Upscaling and frame generation:** With frame generation, frames no longer queue up in front of the screen either
  when V-Sync is forced in NVIDIA's own settings, which is often advised with G-SYNC. The engine did not know about it.
  It now asks the driver (`NvAPI_D3D_GetSleepStatus`) and holds the frames just below what the screen can show: at 144
  Hz, 138 FPS with G-SYNC and 143.7 without. A lower limit you chose stays. The log says what the driver answers,
  including about G-SYNC (`COROQ_DRIVER_VSYNC=0`: the driver is not asked, as before). Not measured on a screen yet.
- **Upscaling and frame generation:** With V-Sync and frame generation, the limit that keeps frames from queuing up
  never takes the game below 29 rendered FPS. At 60 Hz, it left 20 with ×3 and 15 with ×4. Generated frames that come
  too late are dropped there, as before.
- **Upscaling and frame generation:** A "Max Frame Rate" set in NVIDIA's own settings is now read when the game starts.
  With frame generation, that limit can hold each frame back just before it is shown, generated ones included. The
  engine now keeps the game itself just below it, counting generated frames, so that the driver has nothing left to hold
  back. The log gives what it read there (`COROQ_DRIVER_SETTINGS=0`: not read, as before). Not measured yet.
- **Upscaling and frame generation:** With Frame Warp and frame generation together, generated frames went missing, and
  rendered ones came too early. Each time the game delivered a frame, the ones of the previous one that had not been
  shown yet were dropped at once. On a GeForce RTX 5080 that renders 40 FPS, only 53 frames per second then reached the
  screen in the city and 48 on the highway. They are now shown in turn, as without Frame Warp: 82 and 78 in the same
  session, evenly spaced (`COROQ_FRAME_WARP_SERIES=0`: as before). `COROQ_TURNS` can name this switch and
  `COROQ_FRAME_WARP_WITH_FG`.
- **Upscaling and frame generation:** With Frame Warp and frame generation together, the view no longer moves in leaps
  as soon as you turn the camera, nor goes back at every other frame, which made the image flicker. A generated frame
  was first turned all the way to the camera of the game's next frame, and only then toward the mouse or the stick, by a
  limited angle. At 30 rendered FPS, from a turn of 10 to 30 degrees per second on, all the frames between two rendered
  ones thus faced nearly the same way. And a frame shown more than 120 ms after its image was no longer turned at all:
  the generated ones still were, the rendered ones beside them were not. Every frame is now turned from its own camera
  and by the same angle, which fades out between 120 and 240 ms. In a steady turn, each frame moves the view on by half
  to twice an even step, whatever the delay, and the view does not go back when the camera starts or stops
  (`COROQ_FRAME_WARP_EVEN=0`: as before; `COROQ_TURNS` can name it). Drawn without a graphics card, at 30 rendered FPS:
  with ×4 and 120 degrees per second, the steps ranged from 0.05 to 3.3 times an even one, and now from 0.98 to 1; with
  ×2 and 10 degrees per second, shown 115 ms late, the view went back by 4.6 steps at every other frame, and no longer
  does. The band without scenery at the edge of the screen keeps one width, 1 to 2% of the image; it used to change with
  each frame, up to 5%. In a session on a GeForce RTX 5080, with ×2 and the mouse turning the camera at 60 degrees per
  second, the distant scenery now moves by the same step on every frame, within 3%, and never goes back. With the
  previous method, in the same session, it moved 6 to 8 times as far on a generated frame as on a rendered one, and the
  character jumped from side to side on every frame. With ×4, at 20, 60 and 120 degrees per second, the steps are 0.83
  to 1.12 times an even one, read from what the engine itself computes, instead of 0.04 to 4.1 with the previous method.
  With frames 80 ms old, Frame Warp then takes off 29, 10 and 5 ms of latency at these three speeds, where the previous
  method took off 34, 17 and 10.
- **Upscaling and frame generation:** Where DLSS frame generation goes through Streamline, three faults spread over a
  whole session no longer end it. 1,800 frames in a row without a fault clear the count; three faults close together
  still hand over to FSR frame generation (`COROQ_STREAMLINE_FORGIVES=0`: as before).
- **Upscaling and frame generation:** Frame generation that could not be created once, for lack of memory for example,
  no longer stays off until the game is restarted. It is requested again by itself 5 seconds later, then after twice the
  wait at each refusal, five minutes at most, and right away when you turn it off and on (`COROQ_REFUSED_AGAIN_MS=0`: as
  before).
- **Upscaling and frame generation:** DLSS or XeSS that could not be created once, for lack of memory for example, now
  comes back by itself, after the same waits. The image stayed the game's own, stretched and without anti-aliasing,
  until you chose another mode or restarted the game. DLSS Ray Reconstruction turned off for the whole session in the
  same way. On cards with less than 10 GB of VRAM, both can be created again at each menu (`COROQ_REFUSED_AGAIN_MS=0`:
  as before).
- **Upscaling and frame generation:** Frame Warp and image sharpening also come back by themselves, after the same
  waits, when one of their textures could not be created. They stayed off until the game was restarted
  (`COROQ_REFUSED_AGAIN_MS=0`: as before).
- **Upscaling and frame generation:** On RTX 40 and 50 cards, what moves fast and close to the camera, such as cars and
  pedestrians, no longer tears or leaves trails in the frames DLSS generates, and the scenery no longer warps in them
  when you turn the camera fast; only a slight blur remains on wheels. Since 1.2.8, the engine had given DLSS the game's
  motion vectors divided by the size of the image, as Streamline expects them. When DLSS is called directly, it reads
  pixels, so the vectors were as good as missing. They are now given in pixels (`COROQ_FG_MVEC_NORMALIZE=1`: as before).
  So is the jitter, as in NVIDIA's public code, though it changed no image we compared (`COROQ_FG_JITTER_CLIP=1`: as
  before). Seen on an RTX 5080, at 2x, 3x, 4x and 6x: RTX 40 cards run the same code, but none has been tried. Reported
  by Thanatosxps (BenchTests4K), whose test runs on an RTX 5080 led to the cause.
- **AMD:** On Radeon RX 7000 cards, objects that fade from one level of detail to the next no longer discard their
  pixels. A pixel to leave out gets the farthest depth and covers nothing, so the image is the same as before. An
  indirect draw with one of these 13 shaders could make the GPU stop responding (`COROQ_AMD_FADE_MASK=0`: discarded as
  before; `1`: on any Radeon card).
- **AMD:** On Radeon RX 7000 and RX 9000 cards, six shaders, including the ground cover and the glass, no longer ask,
  for each pixel they leave out, which others of its group of four remain. Radeon cards have stopped responding seconds
  after the city appeared with shaders in that form. Such a pixel now runs to the end, as in the other shaders, and the
  texture beside it stays exact. On RX 9000 cards, it stops at once in two of them, the ground cover and a material with
  holes: cards were reported lost with these two running to the end, and no cause was found. A texture can look coarser
  right beside such a pixel there. No player has tried this on an RX 9000 yet: we expect it to end those crashes, but we
  have not seen it (`COROQ_KILL_EXITS=quad-exclusions`: as before; `go-on`: to the end in all of them).
- **AMD:** The Radeon graphics built into Ryzen CPUs and handhelds now get the shader forms and the pipeline safeguards
  written for AMD's driver, like the Radeon cards of their generation. They ran without them. Those of the RX 7000
  generation also keep their prepared shaders across updates, and breakable glass is drawn before the rest on them.
  Those of the RX 6000 generation still run the pixels a shader leaves out to the end, so the texture beside them stays
  exact, and prepare their shaders again with each version (`COROQ_AMD_INTEGRATED=0`: as before).
- **AMD:** Radeon RX 5000 cards now get the shader forms and the pipeline safeguards of the RX 6000, written for AMD's
  driver. Both generations go through the same part of its compiler, and the RX 5000 had none of them. Each keeps its
  own switch. They also keep their prepared shaders across updates, as the RX 6000 do.
- **Intel:** On Arc B cards and the Arc 140V, constants that the GPU itself has just written are read from the GPU
  again. The game's long command lists continue in another list there, and the new one no longer knew what the GPU
  writes in the ones before it: it could take these constants from the CPU's memory, one frame old. The same goes, on
  every card, for a list that continues after a wait. Found on a recorded scene of our own, where the image is now the
  same with and without the cuts (`COROQ_PART_WRITES=0`: as before).
- **Intel:** On Arc cards, the median of three values in a shader now picks its answer as bits when one of the values is
  not a number, as the console does. Intel's compiler can take the usual form for a plain minimum or maximum, which
  answers differently. This concerns the 57 shaders that keep exact numbers, and no visual fault has been tied to it so
  far (`COROQ_ARC_MEDIAN_BITS=0`: as before).
- **Intel:** On Arc A cards, the hair of distant people and many see-through surfaces are now drawn. Their shaders keep
  the largest of several 64-bit values in a texture with a single instruction that these cards do not have, and Direct3D
  12 refused every pipeline that asked for it. The value is now read, compared and written, one pixel after the other in
  a pixel shader, and checked again after the write in a compute shader. The driver is first asked whether it can do
  both; without them, the pipelines stay refused, and the log says what is missing (`COROQ_ARC_TEXEL_MAX=0`: refused as
  before; `1`: on any card).
- **Game (controls):** A connected controller no longer vibrates while you play with the keyboard and mouse. It vibrates
  again as soon as you press one of its buttons or move a stick (`COROQ_RUMBLE_IN_HAND=0`: it always vibrates, as
  before).
- **Game:** Timers no longer run slow. The game also gives the length of each frame in whole milliseconds, and what was
  left of a millisecond was lost for everything that adds these lengths up or takes them off: about 3% of the time at 60
  FPS and 5% at 100. What is left now goes to the next frame, as it already did for the game's own clock
  (`COROQ_CLOCK_CARRY=0`: lost, as before).
- **Game:** Above 60 FPS, nine of the game's movements no longer go too fast, such as how people turn and change pace
  when they walk, and how they follow the slope of the ground. They never took steps shorter than a 60th, a 100th or a
  120th of a second, so they went up to 1.7 times too fast at 100 FPS. People in the water never took steps shorter than
  a 30th, which made them twice too fast at 60 FPS already. They now move by the length of the frame. Nothing changes at
  30 FPS or below (`COROQ_STEP_FLOORS=0`: as before).
- **Game:** Without a frame rate limit, the game's scripts that ask for the frame rate now hear 60, the fastest a
  console has. They heard 1,000, and 120 with a limit of 120: a script that turns seconds into frames with this number
  could wait ten times too long at 100 FPS (`COROQ_SCRIPT_RATE=0`: as before).
- **Game:** Closed while it was loading, the game could stay in memory for up to 20 seconds with its window gone. It now
  ends at once.
- **Game:** Windows' screen saver no longer comes up over the game while you play with a controller. "Keep the screen
  on" asks Windows not to turn the screen off, which, as Microsoft says, does not stop a screen saver. The game's window
  now refuses it while it is in front. Where a company's rules lock the PC, Windows starts it all the same. With "Keep
  the screen on" off (or `COROQ_KEEP_AWAKE=0`): as before.
- **Game:** When a PC goes to sleep with the game open, the game no longer risks being closed on wake. The watchdog that
  ends a frozen game counted the time asleep as time without a frame, and could close the game at once. Time during
  which nothing in the game could run no longer counts, and a game that freezes afterwards is still ended
  (`COROQ_STALL_AWAY=0`: as before).
- **Game:** When the drive that holds the game stops responding for a moment, for example an external drive with a loose
  cable, the game now waits for it and carries on from where it was. It asks again for what it was reading, for up to 30
  seconds, and opens its file anew. After five seconds without an answer, a message asks you to check its connection, on
  loading screens too. Before, the game was told at the first refusal that its data could not be read.
  `COROQ_DISK_WAIT_S` sets the wait in seconds (`=0`: as before).
- **Game (saves):** Saves in the first folder layout now keep their date when the engine moves them to the current one.
  They all took the time of that move.
- **Game:** Screenshots taken with F12 are no longer lost when Windows or an antivirus blocks the Pictures folder. They
  are saved in Coroq's own folder, and the launcher shows them with the others (`COROQ_SCREENSHOTS_KEPT=0`: as before).
- **Game (controls):** Pressing Shift five times in a row, as you do to sprint, no longer opens Windows' Sticky Keys
  window over the game. The same goes for holding down the right Shift key (Filter Keys) or Num Lock (Toggle Keys).
  Coroq turns these three shortcuts off while the game's window is in front, and back on when you leave it, even after a
  crash. Your saved Windows settings never change, and a feature you already use stays on (`COROQ_STICKY_KEYS_GUARD=0`:
  as before).
- **Game (controls):** On a PC set up to type Chinese, Japanese or Korean, Windows' input method (IME) no longer opens
  over the game when you press a key to play. It still works in the box where the game asks for text (`COROQ_IME_OFF=0`:
  as before).
- **Shaders:** On PCs with 16 GB of RAM, Shader Preparation on "Maximum" now uses nearly every CPU thread for as long as
  memory allows. With 3 to 5 GB free, it worked with 2 to 6 threads out of 16: each of its two processes set 512 MB
  aside per compilation, on top of 3 GB for Windows, and counted all the free memory as its own. The engine now measures
  what a compilation takes while it works, and shares the free memory between the processes. Every two seconds, it
  lowers the number of threads if memory runs short: all of them work while 2 GB stay free, half of them while 1.5 GB
  do. "Normal" and "Low" follow the same measure, keep their own limit of threads and leave more memory free
  (`COROQ_PRECOMPILE_MEASURED=0`: as before).
- **Shaders:** On "Normal", Shader Preparation now leaves two CPU threads free, as it should. On a PC with 32 GB of RAM
  and 16 threads, all of them worked: the count is shared between four processes, and it was rounded up in each. When
  one of these processes ends, the others now take over its threads, which stayed idle until the end. On a CPU with 32
  threads, switching from "Normal" to "Maximum" while it works now uses all of them, not 24
  (`COROQ_PRECOMPILE_SHARES=0`: as before).
- **Shaders:** A shader the driver refuses for lack of memory is now tried twice more, 2 and 6 seconds later, when the
  PC seems to have memory to spare. Windows enlarges its page file when it runs out: for an instant nothing more can be
  had, and a moment later there is plenty. The refusal was then taken for one from the driver's compiler, and what the
  shader draws stayed missing until the game was restarted (`COROQ_PIPELINE_OOM_REFUSAL_TRIES=0`: as before).
- **Shaders:** On a PC short of memory, a shader refused for lack of memory is now tried again for as long as the game
  runs, about once a minute after the first tries. It was given up after three, and only the first 64 of a session were
  tried again at all: what the others draw stayed missing until the game was restarted
  (`COROQ_PIPELINE_OOM_RETRY_LASTS=0`: as before).
- **Shaders:** With ray tracing off in the settings, Shader Preparation now compiles the ray tracing shaders in the form
  the game then asks for. It compiled them for ray tracing on, and the game compiled the ones it needs once more while
  you played. Arc cards start with ray tracing off (`COROQ_PREP_RAY_SETTING=0`: as before).
- **Shaders:** Each process of Shader Preparation now asks Windows for the CPU's full speed. The launcher only asked for
  it for the first one, not for those that compile the shaders: Windows may slow such a program down, on battery or on a
  CPU with two kinds of cores. "Low" still saves power (`COROQ_PREP_FULL_CLOCK=0`: left to Windows).
- **Shaders:** The PC no longer goes to sleep while shaders are being prepared. By default, Windows 11 puts a plugged-in
  PC to sleep after 5 or 15 minutes without mouse or keyboard input, depending on the PC, even when the CPU is busy. The
  preparation then stopped until you came back. The screen can still turn off, and on battery the PC sleeps as before
  (`COROQ_PREP_AWAKE=0`: as before when plugged in too).
- **Shaders:** On an Arc B card, the graphics of a Core Ultra 200V and a GeForce GTX, an update no longer translates
  every shader again: the engine now knows which translations it leaves unchanged on these cards too, as it did on the
  others (`COROQ_TRANSLATION_TABLES=0`: every shader again, on any card).
- **Shaders:** When a shader loop reaches the engine's limit of 4,096 rounds inside another loop, the shader now leaves
  both. It went on with the outer loop and could reach the limit again at each of its rounds: up to 4,096 times 4,096
  rounds, long enough for Windows to reset the GPU. An outer loop in which the threads of a group wait for one another
  is not left: the others would wait there forever. No shader of the game is known to reach the limit this way. About
  2,550 of the 19,066 shaders change and are prepared again once (`COROQ_LOOP_LIMIT_NESTS=0`: as before).
- **Shaders:** On NVIDIA and AMD cards, a value that is not a number now gives 1 where a shader takes its minimum with
  one, then its maximum with zero, as on the console. The driver gave 0. None of the game's 134 heaviest shaders does
  this.
- **Shaders:** Every operation whose result goes into the position of a vertex, or into the depth a pixel shader writes,
  is now exact, back to its source, along with the conditions that choose between two of these values. Behind a
  division, or an operation that was already exact for another reason, the driver could still merge operations, so two
  passes of the game could place the same object one bit apart. The game has some 690 pipelines that only draw where the
  depth is equal to that of an earlier pass: windows, glasses, broken glass, the mirror. No fault seen in the game is
  known to come from it. In the 39 shaders that place the trees and the grass, more than a third of the free operations
  become exact, at next to no cost once compiled: no instruction more on NVIDIA cards, 18 out of 56,295 on AMD cards.
  Shaders are prepared again once (`COROQ_FASTFP_WHOLE_POSITIONS=0`: the previous shaders, to the byte).
- **Shaders:** On NVIDIA cards, shaders are now prepared again once Windows has emptied its own shader cache, as its
  storage settings and Disk Cleanup offer to do. The driver keeps there what it makes of each shader. Coroq still said
  that they were ready, and the driver compiled them again during the game, some 1,000 seconds of CPU time. Before each
  start, Coroq now checks whether the file that its preparation filled is still there. It prepares again twice at most
  for the same driver and shaders, so a tool that empties this cache every day does not make you wait every day
  (`COROQ_PREP_WINDOWS_CACHE=0`: not checked, as before).
- **Command line and MCP:** `crash list` and `crash show` now give the faulting module, its offset, the exception and
  the known fix, as their help says. These fields stayed empty.
- **Setup:** During the installation and on the last page, the logo now lines up with its panel and its text.
- **Setup:** Choosing `%LOCALAPPDATA%` as the folder installed Coroq around its own saves, and the launcher did not
  open. Setup now uses the usual folder instead, `%LOCALAPPDATA%\Programs\Coroq`.
- **Setup:** The game now starts on PCs without Microsoft's Visual C++ runtime, or with an old one. The three files it
  needs come with Coroq, beside the engine. With the ZIP, or if you refused Setup's administrator prompt, the engine
  stopped at once with the code `0xC0000135`.
- **Setup:** On a PC without a recent Visual C++ runtime, Windows no longer asks for administrator rights in the middle
  of the installation. Coroq Setup is 18 MB smaller.
- **Setup:** The Coroq Setup window now fits on small screens, and on a 1080p screen where Windows scaling is set to
  175% or 200%. It was taller than the screen, so the Install button was half hidden under the taskbar or out of sight.
  When there isn't enough room, the page scrolls.
- **Stops:** After a crash, the game's window could stay frozen for 40 seconds, or for good when `coroq-watch.exe` was
  missing. Windows holds every other thread while it writes the memory dump of the report, and one of them could hold
  what the dump was waiting for. The dump now takes 20 seconds at most, with or without `coroq-watch.exe`, and the text
  of the report is on the drive before it begins (`COROQ_CRASH_DUMP_LIMIT=0`: as before).
- **Diagnostics:** A graphics card simulated with `COROQ_CARD_EMULATE_MB` left the game 250 to 500 MB less than its
  size. Windows keeps 768 MB of any card for itself, while the simulation counted 512 and rounded the rest up. It now
  counts what Windows keeps (`COROQ_CARD_EMULATE_KEPT_MB=512`: the previous calculation).
- **Diagnostics:** The log now writes the counts of the "Steady water ripples" setting only when they change, twice a
  minute at most. These lines came back every three seconds, four at a time, changed or not.
- **Diagnostics:** The lines of `COROQ_FRAME_CHAIN` now follow a thread that helps with the pass over the game's
  descriptor heap back to the thread that gave it work. They stayed on it, and put most of the frame down to "another
  thread".
- **Diagnostics:** When a damaged block of memory ends the game (code `0xC0000374`), the crash file now names the module
  that found the damage, its thread, the calls that led there, and what Windows says about the block. It only said that
  Windows had stopped the game: the calls were in `crashes.log` alone (`COROQ_CRASH_HEAP=0`: as before).
- **Crash reports:** When a call to Windows' own memory fails on damaged lists (code `0xC0000005` in `ntdll.dll`), the
  crash file is now written at once, without using that memory, and the next start watches the memory as it does after
  `0xC0000374`. The failed call keeps that memory locked, and the report needed it: after 30 seconds, the game closed
  without one (`COROQ_CRASH_HEAP=0`: as before).
- **Diagnostics:** When Windows has no memory left to give and a call to the graphics card fails because of it, the
  crash message now says that the game ran out of memory, with the advice about the paging file. It said that the
  graphics card had run out of memory, which sent players to the wrong settings. The card is only named when the PC
  still had 1 GB to give.
- **Diagnostics:** When the GPU stops responding, the first thread to notice it writes the report. When that was not the
  one that waits for the GPU's work, but for example the one that watches for a frozen image, the report named none of
  the lists on the GPU, and the trace of the next session gave "no marker" for each draw. Every thread now reads the
  work in flight, and waits up to a quarter of a second for it when another thread is using it: the report names the
  programs of each list from the first stop on, and the draw the GPU was at in the session after it.

## [1.4.2] - 2026-12-23

Higher FPS on GeForce cards with Reflex on and frame generation off, DLSS, FSR and XeSS mode changes without a white or
zoomed-in frame, shaded areas that keep their light through a mode change, fewer double stutters, night lights that keep
their color with DLSS 5, fewer stutters from F9 and F10 when the GPU is busy, fewer crashes from the game's scripts, a
launch window that stays until the game appears, a loading message that leaves as soon as the world is ready, and lower
RAM usage while you play. Shaders prepared with 1.4.1 stay ready.

### Added

- **Engine and performance:** `COROQ_JOB_DOOR=2`, off by default and still being measured: up to two of the game's
  update threads stay awake for 50 microseconds when they run out of work, and are the first to get the next job. In the
  city, a thread is needed again within that time seven times out of ten, and the update has to wait for Windows to wake
  it. `COROQ_JOB_DOOR=<threads>:<microseconds>` sets both numbers. It can take turns in a measured run (`COROQ_TURNS`).
- **Engine and performance:** `COROQ_RECORDER_PLACE=other`, off by default and still being measured, for CPUs with two
  L3 domains: the threads that record the frame run on the domain the game does not use, except the one recording the
  lighting, for as long as it does. This leaves the game's update and the lighting more room on their own domain, which
  is full in the city. `any` lets these threads run on both. It can take turns in a measured run (`COROQ_TURNS`). The
  log says how often a thread moved and how long that took.
- **Engine and performance:** `COROQ_JOB_PLACE=five:other`, off by default and still being measured, for CPUs with two
  L3 domains: the five threads of the second group that updates the game run on the domain the game does not use. Its
  own is full in the city, and those five wait the longest for a free core. `COROQ_SOUND_PLACE=other` does the same for
  the thread that mixes the game's audio, which takes 7 ms of CPU time per frame ahead of every other thread. `any`
  instead of `other` lets them run on both domains, and both switches can take turns in a measured run (`COROQ_TURNS`).
  `COROQ_LAYER_THREADS_ON=any` lets the engine's own threads run on both domains too.
- **Engine and performance:** `COROQ_LISTS_NOTED=1`, off by default and still being measured: the game's own thread only
  notes down what it records for its lighting, and other engine threads carry it out, several command lists at once. The
  frame waits for that one thread, which spends most of its time in the engine. The game's other threads work as before
  (`all`: every list; `COROQ_LIST_TRANSLATORS`: how many threads carry the lists out).
- **Engine and performance:** `COROQ_LISTS_OPENED_LATE=1`, off by default and still being measured: when the game resets
  a command list, the engine thread that writes its commands opens it for the driver, instead of the game's own thread,
  and a list the game closes empty is not opened at all. It can take turns in a measured run (`COROQ_TURNS`).
- **Engine and performance:** `COROQ_DLSS_START_AHEAD=1`, off by default and still being measured, for NVIDIA cards:
  NVIDIA's DLSS library starts alongside the game instead of holding it up for about three seconds at every launch. The
  game only waits for it when it creates its upscaler, with frame generation on as well. The first launch after an
  update of Coroq, the driver or the DLSS files waits as before, as does one with MFG Unlocker loaded or with frame
  generation on and the upscaler off, and any launch once two of them stopped while the library was starting.
- **Engine and performance:** `COROQ_DRAWN_IN_HOLD=1`, off by default and still being measured: shader pipelines drawn
  in earlier sessions are compiled during the last three seconds of the wait in the menu, once all the others are done,
  by three quarters of the engine's workers at most and after the game's own work. They were all compiled at the end of
  that wait, and the world could not start without them.
- **Engine and performance:** `COROQ_KEEP_WORLD_LOAD=behind`, off by default and still being measured, for loading into
  the world: shader pipelines that the game creates there, and that no earlier session has drawn, are compiled after all
  the others, by a quarter of the engine's workers at most, and the game no longer waits for them before the world
  appears. On a CPU with 12 threads or fewer, they are left until the world is on screen.
- **Engine and performance:** `COROQ_OBJECT_HEAPS=1`, off by default and still being measured, for cards with Resizable
  BAR: the small buffers the game writes itself, which the engine keeps in VRAM, share heaps of 4 MB. Windows allocated
  each of them separately: about 3,300 for the first frame of a world, which waited for them, and 60 to 250 in the long
  frames after a camera jump. Four empty heaps are kept ready, made on a thread of their own
  (`COROQ_OBJECT_HEAPS_AHEAD=0`: made when an object needs one). `auto` only does it on cards with 12 GB or more.
- **Engine and performance:** `COROQ_VIEW_HEAP_STRIPES=4096`, for trials: the threads that go through every buffer the
  game shows the GPU, before the first frame of a world, share 4,096 locks instead of 64. When one of them waits for
  VRAM, the others no longer get stuck behind it within 64 buffers. It stays at 64 for everyone else.
- **Memory and streaming:** `COROQ_COPY_SLAB_SPARES=1`, off by default and still being measured: when several threads
  each make a heap of small copies in VRAM at the same moment, all of them are kept for the next copies. Otherwise all
  but the first are given back at once: nearly half of those made while a world loads.
- **Memory and streaming:** `COROQ_BUFFER_AHEAD_LOADING=1`, off by default and still being measured, for loading into
  the world: the copies the GPU needs of the game's buffers are made while the game loads them, 64 every 16 ms at most,
  on a low-priority thread. They stay under 256 MB, about what the first frame of a world takes, and stop when the card
  or the PC runs short of memory. That frame had to make nearly all of them at once, and waited for them.
- **Upscaling and frame generation:** `COROQ_FSR_FG_ASYNC=1`, off by default and still being measured: the GPU makes
  FSR's generated frame on a compute queue of its own, alongside the game's next frame instead of ahead of it (`high`:
  on a queue that goes before the others). The generated frames are the same. The GPU should spend less time on each
  frame, mostly on Radeon cards. The log gives the time these frames take there, and `COROQ_TURNS=COROQ_FSR_FG_ASYNC:7`
  compares both in one run. It does nothing on an RX 9000, where AMD's own swap chain makes the generated frames.
- **Upscaling and frame generation:** `COROQ_NR_ASYNC=1`, for trials on cards that support DLSS 5's neural rendering:
  its model runs on a compute queue of its own, alongside the game's next frame instead of ahead of it, and DLSS frame
  generation makes its frame right behind it, on a graphics queue of its own. The images are the same. Higher FPS is
  expected, with each frame a few milliseconds later on screen. It asks for hardware-accelerated GPU scheduling; where
  Windows or the driver refuses, everything stays on the game's queue and the log says why.
  `COROQ_TURNS=COROQ_NR_ASYNC:8f` compares both in one session. Off for everyone.
- **Upscaling and frame generation:** `COROQ_FG_WAIT_BY_PICTURES=1`, for trials with frame generation: the game's next
  frame only waits until the screen has taken the two frames it writes over, not the last one sent. When Windows holds a
  frame back, the game keeps one more frame of margin. Off for everyone.
- **Upscaling and frame generation:** `COROQ_PRESENT_QUEUE_FIRST=1`, off by default and still being measured: with frame
  generation, the screen sometimes stays on the same frame for 35 to 50 ms although the next two are ready, while the
  GPU works on the game's next frame. With the switch, that frame waits until the one sent to the screen has gone, for 2
  ms at most. It can take turns in a measured run (`COROQ_TURNS`). `=1` puts that wait behind the work the GPU already
  has, 10 to 20 ms of it. `=2` puts it there in advance, at the point where the GPU was when the same frame, rendered or
  generated, was sent in the last four cycles.
- **Upscaling and frame generation:** `COROQ_PRESENT_QUEUE_WAKE=1`, off by default and still being measured: with frame
  generation, the GPU now and then leaves the frame to display waiting for 10 to 50 ms although nothing holds it back,
  and the screen stays on the one before. With the switch, when a frame has not left 2.5 ms after it was sent, two other
  queues of the same priority get one small task each, which wakes the GPU's scheduler; the game's next frame never
  waits for it. On a GeForce RTX 5080 at 1440p, with DLSS and one generated frame per rendered frame, a trial that acted
  after 9 ms ended all 42 of these stalls 1.3 to 3.6 ms later, where they lasted 16 ms more without it (median of 30).
  The log gives the time these frames stay, and `COROQ_TURNS=COROQ_PRESENT_QUEUE_WAKE:10` compares both in one session,
  without `COROQ_CARD_HELD`, whose own small tasks do the same.
- **Diagnostics:** More switches can take turns in a measured run (`COROQ_TURNS`): `COROQ_RECORDER_PLACE`,
  `COROQ_JOB_DOOR`, `COROQ_JOB_PLACE`, `COROQ_SOUND_PLACE`, `COROQ_LISTS_NOTED` (the lists of named phases, not `all`),
  `COROQ_LIST_TRANSLATORS_ON`, `COROQ_PRESENT_QUEUE_FIRST`, `COROQ_DLSS_NR_LIGHTS`, `COROQ_LISTS_OPENED_LATE` and
  `COROQ_FEED_SCATTER`.
- **Diagnostics:** When the queue that presents frames stalls, `COROQ_CARD_HELD` also says what changed in VRAM around
  that moment (creations, releases, tile mappings), and how long two other queues of the same priority, which present
  nothing, take for a small job given to them then. This tells a GPU that is busy elsewhere from a screen that takes no
  frame.
- **Diagnostics:** `COROQ_RAIN_FIX=1` now makes it rain in a benchmark too, where the weather of the route is wet.
  Without it, a benchmark stays dry, as before.
- **Diagnostics:** When the GPU is held back by the screen, the line of `COROQ_CARD_HELD=<milliseconds>` also says which
  command list last read the frames that the game's next frame writes over.
- **Diagnostics:** `COROQ_BENCH_MENU_S=<seconds>`, for tests, keeps the benchmark in the game's menu until that many
  seconds after the engine gives the menu its input back, as a player who clicks would, so that a run measures the
  loading a player sees. Unset, the benchmark leaves the menu at once, as before.
- **Diagnostics:** `COROQ_MEMORY_CENSUS=1` also tells how much of the system heaps each library holds, such as the
  graphics driver, Direct3D or the game, and how much of the game's largest blocks and of its audio memory holds
  anything at all. It shows where memory is allocated and never used.
- **Diagnostics:** `COROQ_NR_TIMING=1` logs every minute how much GPU time goes to DLSS 5's model and to the engine's
  own two passes around it, with and without the lights given back.
- **Diagnostics:** `COROQ_FRAME_RECORD=<folder>`, for tests only: the engine writes a few real frames of the benchmark
  to that folder, with their ray tracing, checks what it wrote against memory and says in the log when it is done.
  `COROQ_FRAME_RECORD_AT` sets when (`2:-4`, four seconds before the flight over zone 2; `@<frame>`) and
  `COROQ_FRAME_RECORD_FRAMES` how many (4). `coroq-engine frame-replay <folder>` then plays them again without the game,
  on the GPU or on Windows' software renderer, in a few seconds. It compares each frame with the recorded one, or with
  an earlier replay's, and gives the CPU time, the time the GPU works and the time to its end, by call and by pass, over
  as many loops as asked (`--loops`). `--tables`, `--deep` and `--reads` look for the first difference in the game's
  memory, in what only the GPU holds and in what the engine reads. The upscalers' own passes are not recorded: record
  with `COROQ_UPSCALER=off`. When the PC runs low on RAM, the engine stops recording, keeps the complete frames it has
  and says so in the log; the game goes on. A recording holds the game's data and stays on the PC that made it. None of
  this runs without the variable.
- **Diagnostics:** `coroq-engine frame-replay` can play the frames on one graphics card of the PC and no other
  (`--card 1002:73ff`), play only the first ones (`--frames`), and send the GPU short pieces, one at a time, stopping at
  the first that runs longer than a limit (`--short <ms>`). A real card only plays the frames freely once the same
  engine, with the same settings and the same driver, has played them that way on it. `--pipelines` only compiles the
  pipelines the frames need and keeps them for the next replay. Frames from two different cards are compared with a
  tolerance too. Windows' own software renderer stops at the first mesh drawn without a pixel shader:
  `COROQ_D3D12_WARP_DLL=<file>` takes a newer one.
- **Diagnostics:** The log line on memory the game waited for, and the one on a frame spike, count the buffers made one
  by one in the VRAM that the CPU writes to: on a card with Resizable BAR, each object the game writes has one.
  `COROQ_LOCK_WAITS=1` counts the waits to upload what a new copy holds.
- **Diagnostics:** The log tells how long the game takes to request its shader pipelines at startup, about 60,000 in a
  row, on how many of its threads, and how much of that time goes to the engine.
- **Diagnostics:** With ray tracing on, the log says how long the driver takes to record the first structure of each
  kind. A driver may compile shaders of its own there, and this tells whether shader preparation had already done it.
- **Diagnostics:** The file written by `COROQ_FRAME_CHAIN` now says which phases of the game's frame recorded the
  command lists of each submission, and how long the GPU took over each list on the engine's own two queues, beside the
  game's. Its time-of-day rows also give the counter that the file of `COROQ_PRESENT_TIMES` uses.

### Changed

- **Launcher and in-game menu:** In all nine languages, the texts of the game page and of the settings, in the launcher
  and in F10, now use the words PC players use, such as crash, VRAM, GPU, FPS, frame, render resolution or recompiling
  the shaders, instead of describing them. The frame rate limit now has the same name everywhere, with FPS in it in
  every language but English and Chinese.
- **Launcher:** Lower RAM usage while you play: ten seconds after the launcher goes to the background, about 180 MB of
  its memory leaves RAM. It comes back with the launcher's window (`COROQ_LAUNCHER_LEAVES_RAM=0`: as before).
- **Launcher:** The old performance monitor window, which only `--monitor` opened, is gone. Nothing sent it the game's
  figures, so it stayed empty. The Live view of the Performance tab and the F9 panel show them.
- **Performance panel and in-game menu:** The last line of the F9 panel's advanced view no longer wraps onto a second
  one and is easier to read: its text has more contrast, and a thin rule sets it apart. Coroq's version, the console and
  the low latency mode are on the left, the CPU, the graphics card and the time played on the right. The versions of the
  driver and of Windows are no longer there: the launcher's diagnostic export has them.
- **Engine and performance:** While the launch screen is up, the game's own frames behind it, which nobody sees yet, are
  limited to 120 FPS. They are empty, and used to run at 600 to 1,000 FPS for several seconds (`COROQ_LAUNCH_PACE=0`: as
  before).
- **Engine and performance:** On AMD cards, shader preparation now ends by building a few small ray tracing structures
  of the kinds the game uses. AMD's driver compiles shaders of its own the first time an application builds one of each
  kind, and the game had to wait for them. In a trial that builds the same kinds on a Ryzen's integrated graphics, on a
  busy PC, this took 7.4 seconds in all, with stalls of up to 1.8 seconds, and 9 ms the next time. No other AMD card has
  been measured yet. The driver keeps the result for the engine, so this is done once per driver and version of Coroq
  (11 seconds on that chip), in a separate process that is stopped after two minutes at most, and shader preparation
  goes on without it if it fails (`COROQ_PREP_RT_BUILDS=0`: never, `1`: at each preparation, on every card).
- **Engine and performance:** At startup, the engine now checks each shader from earlier sessions once, instead of every
  time their list names it: 19,000 shaders, named 170,000 times. This saves about 0.6 seconds on the thread that does it
  (`COROQ_REPLAY_SHADER_RESOLVE=0`: as before).
- **Engine and performance:** At startup, the game requests 58,000 shader pipelines in a row, and the engine goes
  through 86,000 from earlier sessions. They share only 1,700 graphics states, which the engine wrote out in full
  144,000 times to identify the pipelines. It now writes out each one once (`COROQ_PIPELINE_STATE_SHARE=0`: as before).
- **Engine and performance:** At startup, the name of each shader pipeline from earlier sessions is worked out once
  instead of two or three times, a second each time. The pipelines the world waits for are compiled after that, so they
  are ready sooner. The launcher reads its two lists the same way when it checks what is left to prepare before each
  launch.
- **Memory and streaming:** On PCs with 24 GB of RAM or less, shaders from earlier sessions are read directly from their
  file instead of being copied to RAM: about 200 MB less throughout the session, and twice that at startup. Windows can
  drop these pages when RAM runs low (`COROQ_SHADER_FILE_MAPPED=0`: copied, as before).
- **Memory and streaming:** `COROQ_UPLOADS_LEAVE_FULL_CARD=1`, off by default until it has been played, for cards under
  9 GB: the memory that carries data to the GPU moves from VRAM to RAM, but only once VRAM has been full for 5 seconds
  in a row and the PC has room for it, with 512 MB of RAM left free. Nothing changes where the driver already keeps that
  memory in RAM.
- **Upscaling and frame generation:** Higher FPS on NVIDIA cards with Reflex set to On or Boost, now without frame
  generation too: Coroq's own low latency stands in for the driver's sleep, which left the GPU without work. On a
  GeForce RTX 5080 at 2560x1440, the city runs at 62.0 FPS instead of 56.7 and the highway at 53.5 instead of 50.5 with
  the console's settings (60.7 and 54.6 in a second run, with the engine of this version); with DLSS Quality, 59.7
  instead of 53.7 and 52.4 instead of 49.0. This adds 1 to 2.5 ms between the update and the screen, out of about 42,
  and the slowest frames are shorter. Where a frame rate limit or the screen sets the pace, Reflex waits as before,
  including with vertical sync forced in NVIDIA's own settings: its sleep comes back once the screen has kept two
  finished frames waiting for 16 frames. Boost keeps the GPU's clocks high with either, including where Reflex pauses.
  The F9 panel names the one at work. Off stays off, and nothing changes on AMD and Intel cards
  (`COROQ_TICK_PACE=frames`: only while Coroq generates frames, as in 1.4.1; `0`: never).
  `COROQ_TURNS=COROQ_TICK_PACE:8` compares both in one session.

### Fixed

- **Launcher and in-game menu:** The help for DLSS 5 now says that its file comes with Coroq and that there is nothing
  to download. It asked for "NVIDIA's signed DLSS 5 file", as if you had to find it yourself.
- **Launcher:** After you restore a copy of your saves, or delete them, the launcher now opens even while another
  program, such as an antivirus, is using one of the old files. It did not open until that program let go, and never
  again if one of them was read-only. What cannot be deleted right away is removed at a later start.
- **Launcher:** Exporting all the phone's photos now says how many could not be read and were left out. It used to say
  "Photos exported" even then.
- **Launcher:** Double-clicking Play no longer opens the log over the game. The second press of a double-click is now
  ignored when something else has come under the mouse: another page, a question, a button that changed. Holding Enter
  no longer answers the question it has just opened. The same goes for Coroq Setup.
- **Launcher:** The window that opens once a report is saved from the shortcut now says so in its title, with the file's
  path under it. The title was the path itself, cut in two.
- **Launcher:** In a narrow window, long names in a comparison of runs, the 1% low of each place and the title of the
  blind comparison now wrap to a second line. They were cut off with dots, mostly in Russian.
- **Launcher:** The note about complete shaders fits on one line in Chinese.
- **Launcher:** In a very narrow window, the name of a setting is no longer cut in the middle of a word, as the aspect
  ratio's was in Russian.
- **Launcher:** In a narrow window, Revert and Save turn into icons beside a changed preset when their labels leave no
  room for its name. The name was cut off, or ran over the edge of its card.
- **Launcher:** Two lines of the mods page are now shown in full: the question about starting without mods, in five
  languages, and, in French, where a script goes.
- **Launcher:** At the first launch, the last step is now checked off once the shaders are ready, like the others. It
  kept its number beside a page saying that everything was ready.
- **Launcher:** At the first launch, in a small window, the reason a folder is refused now comes into view. It stayed
  below the visible part of the page, so nothing seemed to happen.
- **Launcher:** When DLSS 5's file, `nvngx_dlssnr.dll`, is missing, changed or not signed by NVIDIA, its row now says so
  with the folder, offers to repair, and only leaves Off to choose. Your choice is kept, and comes back as soon as the
  file does. Auto and On could be chosen there, and did nothing. On an RTX 50, another version signed by NVIDIA stays
  allowed, as in the game (`COROQ_NVIDIA_FILE_CHECK=0`: as before).
- **In-game menu:** The "Loading the world" message, full screen or as a small badge, now disappears as soon as the
  world is ready: two seconds in a row without blocky artifacts, shaders compiled, most of the world's ray tracing
  structures there, and at least three seconds after the game's first frame. It also waited for a lull that a living
  city hardly ever has, and stayed up for 17 to 25 seconds in four sessions out of five (`COROQ_CURTAIN_CLEAN=0`: as
  before).
- **In-game menu:** Going from an upscaling mode to a percentage with the same render resolution, such as Quality to 67%
  at 1440p, no longer freezes the game for a moment: its render targets are not rebuilt (`COROQ_SAME_SIZE_NO_RESET=0`:
  as before).
- **In-game menu:** Double-clicking the left half of "Quit game", or "Restart", no longer closes the game before you can
  read its question: the answer came up under the mouse. In a list, a double-click could also change the row under it.
  The second press of a double-click is now ignored when something else has come under the mouse
  (`COROQ_F10_SECOND_PRESS=0`: as before).
- **In-game menu:** When DLSS 5 cannot run because `nvngx_dlssnr.dll` is missing, its signature is not NVIDIA's or, on
  an RTX 50, the driver is too old, its row in F10 now says which and what to do, in your language. It used to only
  point to the log.
- **Performance panel and in-game menu:** The memory for the text, shapes and glass effect of F9 and F10 is now
  allocated in advance, and kept while they show, instead of while they are being drawn. That is the likely cause of
  overlay draws of up to 160 ms while the GPU was busy, each of which held a frame as long
  (`COROQ_OVERLAY_MEMORY_AHEAD=0`: as before).
- **Launch window:** Coroq's launch window now stays up while the game's own picture is still black, for 25 seconds at
  most after the shader pipelines, and leaves when the menu or the world shows. It left as soon as the pipelines were
  compiled, so a dark screen of a second or two could follow in a benchmark started from the launcher. As it leaves, it
  no longer covers another program's window or an error message, and it does not come back once the game quits.
- **Engine and performance:** Less shader compilation stutter: a pipeline compiled while the world loads, then drawn for
  the first time, is now remembered like any other, and is ready before its first draw in the next session. It was
  forgotten, and could be compiled at that draw instead.
- **Engine and performance:** Fixed two more possible crashes when the game looks for the ground under a character: its
  list of contacts could be gone while its count was not. The search now answers as it does for an empty list
  (`COROQ_ENTITY_FAULT=1`: as before).
- **Engine and performance:** When one of the game's scripts reads a field of a missing object, it now gets 0 and goes
  on, as it does through a null pointer since 1.4.1. The whole call ended there (`COROQ_SCRIPT_SKIP=0`: it ends at the
  first read).
- **Engine and performance:** Fixed a crash when one of the game's scripts copied a block out of a missing object, or
  into one. The fault came from Windows' own copy function, where the engine did not look for a script. A block that is
  read is now full of zeros and the script goes on. A block that is written ends that script call, like any other write
  through a null pointer (`COROQ_SCRIPT_SKIP=0`: the game crashes, as before).
- **Engine and performance:** Fixed a crash when one of the game's scripts divided by zero. Now that reading through a
  null pointer gives 0, a script can divide by what it got there: that script call ends, and the game goes on
  (`COROQ_SCRIPT_SKIP=0`: the game crashes, as before).
- **Engine and performance:** When one of the game's scripts reads at an offset from a null pointer, it now gets 0 and
  goes on, as it does through the pointer itself. The whole call still ended there (`COROQ_SCRIPT_SKIP=0`: it still
  does).
- **Engine and performance:** When one of the game's scripts asks for the length of a missing list, or for one of its
  elements, it now finds an empty list and goes on: the length is 0, and an element is 0 as it is past the end of any
  list. The whole call still ended there (`COROQ_SCRIPT_SKIP=0`: it still does).
- **Engine and performance:** Fixed a crash when one of the game's scripts read or wrote 16 bytes at once in a missing
  object: the CPU refuses most of these addresses as misaligned. A read now gives zeros and the script goes on, and a
  write ends that script call (`COROQ_SCRIPT_SKIP=0`: the game crashes, as before).
- **Engine and performance:** Fixed stutters that kept coming back at the same spots when more than four fifths of VRAM
  was in use: two or three frames of 40 to 80 ms in a row, on cards with little VRAM and on an RTX 5080 with DLSS 5 and
  Ray Reconstruction. Some of the game's data left VRAM to save about 10 MB, then came back all at once a moment later.
  It now stays there (`COROQ_DIRECT_READS=1`: as before).
- **Engine and performance:** When the card or the PC runs low on memory, a shader pipeline compiled in advance is no
  longer thrown away at the very moment the game draws with it. That draw was missing for one frame, and for good when
  the game makes it only once, as it does for a character's decorations.
- **Picture:** After a mode change, shaded areas no longer turn too dark for one to two seconds: over 13 changes, they
  kept at least 91% of their light from the first frame, instead of 66% at worst. The indirect light the game keeps
  around the camera has the same size in every mode, yet the game cleared it at each change and then treated it as
  valid, so it had to build up again from nothing. It is now kept (`COROQ_KEEP_WORLD_LIGHT=0`: emptied, as before).
- **Upscaling and frame generation:** DLSS Ray Reconstruction no longer has to be compiled in the middle of the game on
  an RTX 50 that had no VRAM to spare for it at the first launch. A small one is now created once during loading, so
  that NVIDIA's driver compiles it there (`COROQ_DLSS_AHEAD_SMALL=0`: as before).
- **Upscaling and frame generation:** Closing F10 after two mode changes or more no longer freezes the game for a
  quarter of a second. With the menu open, only the first change prepared frame generation for the new size; after a
  second one, that was left until the menu closed. Every change now prepares it, whether the menu is open or not.
- **Upscaling and frame generation:** A mode change no longer waits while the memory of NVIDIA's old components, about
  280 pieces, is given back to Windows one piece at a time: it took 0.1 to 0.2 seconds, on the game's thread or while
  DLSS waited, before the new frame generation could be started. A thread of its own does it now.
- **Upscaling and frame generation:** The first frame after a mode change is no longer washed out or zoomed in: it was
  built from what the game had ready for the previous size. The frame on screen now stays until the first one made for
  the new size, for three frames at most, with DLSS, FSR, XeSS, no upscaling and the game's own scaling alike
  (`COROQ_FIRST_PICTURE_GUARD=0`: as before).
- **Upscaling and frame generation:** The first frame after a mode change, which nobody sees, no longer waits for the
  upscaler to be created for the new size: it goes on without it. The game's thread waited for all its components, frame
  generation's included, before it sent a frame that was never shown (`COROQ_FIRST_PICTURE_GOES_ON=0`: it waits).
- **Upscaling and frame generation:** During a mode change, the game's threads no longer wait for Windows to give each
  new render target its memory: that took 0.2 to 1 second in all for the thread that sends the frame. The GPU's queues
  wait for that memory before the first work that can use it, and NVIDIA's new components wait for theirs once, at the
  end, instead of piece by piece (`COROQ_TEXTURES_READY_LATER=0`: as before).
- **Upscaling and frame generation:** With DLSS 5, street lights, lit signs and red beacons no longer turn gray at
  night: NVIDIA's model brought a white lamp down to 160 out of 255. A light now keeps at least 95% of its brightness in
  each color. Whatever the model does not darken, and everything that is not bright in the game's frame, stays as the
  model made it. This takes 0.01 ms per frame on an RTX 5080 at 2560x1440 (`COROQ_DLSS_NR_LIGHTS=0`: its output as it
  is).
- **Upscaling and frame generation:** The views of the old render targets that a mode change leaves behind are now
  released once the GPU is done with every command list the game had recorded by then, including those not sent yet.
  Only the sent ones were waited for, so a list sent later could have read black through such a view; none was open in
  the eight changes measured (`COROQ_LIST_FENCE=0`: only the sent ones).
- **Upscaling and frame generation:** During a mode change, the game's old render targets, 1.3 to 2.9 GB of them at
  1440p, now leave VRAM before the new ones come when there is no room for both. They stayed until the new mode had
  drawn its first frame or two: each waited for a command list that the game had opened after letting it go, and now
  only waits for the lists open at that moment. To make room, Windows moved other programs' memory to RAM, and a new
  render target then took up to 0.2 seconds (`COROQ_OLD_TARGETS_FIRST=0`: never, `=1`: always).
- **Upscaling and frame generation:** After a stutter, the game no longer slows down a second time a few frames later:
  Coroq's own low latency took that one long frame for a slower GPU and held the next ones back. By calculation, a frame
  of 100 ms where the others take 21 cost 153 ms in all, and now costs 82. That wait was already at work in 1.4.1 with
  frame generation, on every make of card.
- **AMD:** On a Radeon RX 9000, the game no longer freezes while FSR frame generation gets ready, when the world appears
  and after a mode change. FSR's generator is now created alongside the game, whose own frames are shown until it is
  there. The log says how long it took, a time no such card has measured for us yet (`COROQ_FSR_CONTEXT_APART=0`:
  created between two frames, as before).
- **Game (saves):** Fixed five rare problems with a save in the first folder layout that another program is using, or
  that the disk has no room for: a new save could fail as that program let go, a save deleted in the game could come
  back, what was left of the old folder stayed on the disk, each folder in use delayed the list of saves by another 1.5
  s, and the log did not say why a save was missing.
- **Game (saves):** Saves no longer go missing from the game while another program, such as an antivirus or a backup
  tool, is using their older version. The game did not see such a save at all, and its next one was refused. The current
  version is now read whatever is left beside it, and the log says when a save cannot be read.
- **Setup:** On installer pages longer than the window, the text now fades out at the edge where more follows. It was
  cut through the middle of a line.
- **Setup:** In Russian, the first page of the installer fits its window. It scrolled by a few pixels, with a scroll bar
  beside it.
- **Setup:** In Russian, the installer shows sizes in Russian units, as the launcher does.
- **Setup:** Uninstalling Coroq can now also remove your settings, saves and shader cache. The option was always grayed
  out, with no explanation. Settings and saves go to the Recycle Bin, after a second question that gives their number
  and size, and anything it refuses stays where it was. The cache is deleted. Folders you chose yourself are left alone.
- **Diagnostics:** With a `settings.ini` first written by 1.3.0 or older, the log no longer warns at every start about a
  setting that is gone.
- **Diagnostics:** Log lines that came up as warnings in every normal session, or on every full card, are plain lines
  now: a warning is worth a look again.
- **Diagnostics:** When the engine drops a draw or a dispatch whose numbers come from the GPU, the log says what was
  missing. Without ray tracing, the ones left out on purpose are no longer a warning.
- **Diagnostics:** The log no longer repeats the whole VRAM budget each time Windows' figure moves by a few megabytes.
  It did so over ten times in some seconds, and for up to two fifths of its lines. It now says it when the budget really
  changes.

## [1.4.1] - 2026-12-23

Less delay with generated frames, shorter stops when the upscaling mode changes while playing, game scripts that can go
on after a fault, XeSS ready before the world on Intel Arc, upload memory given back sooner, a page file that leaves
memory to the game while it grows, and menus that tell the exact render size. Shaders prepared with 1.4.0 stay ready.

On a GeForce RTX 5080 at 2560x1440, with DLSS Quality, Ray Reconstruction, DLSS 5 and frame generation 2x, the time from
computing a picture to showing it went from 92 to about 70 ms in the city and from 98 to about 80 ms on the fast road.

### Added

- **Launcher and in-game menu:** `COROQ_TICK_PACE=1`, for trials, now also offers the engine's own low latency on AMD
  and Intel cards, beside Anti-Lag 2 or XeLL: Off, Coroq, or the one of the card's maker. Coroq's works at once and asks
  nothing of the driver; the maker's starts at the next launch. It steps aside while the maker's works, and takes its
  place when the driver refuses it. Without it, the menus stay as they are.
- **Launcher and in-game menu:** On AMD and Intel cards, the row of Anti-Lag 2 or XeLL says that frame generation keeps
  Coroq's own low latency on, while that is so: FSR generates the frames, and the maker's low latency is not at work.
  The help of these rows, of NVIDIA Reflex and of the command line's `reflex` say when Coroq's works, and that it was
  measured on a GeForce card alone. A benchmark on those cards names it among its settings.
- **Engine and performance:** `COROQ_FRAME_CHAIN=1` also tells the waits for a lock another thread holds.
- **Engine and performance:** `COROQ_PHASE_FILL=1`, off by default and still being measured, keeps the recording threads
  at work. One of them follows the game's order instead of two, a phase whose objects are still being listed is left for
  the first one that is ready, and a thread back for more takes the heaviest phase from 1.2 ms of work on
  (`COROQ_PHASE_PICK_US` still sets it). It should end the recording 0.5 to 0.9 ms sooner when the lighting is in parts.
  The card gets the lists in the game's order, as before. `COROQ_PHASE_FILL=alternate` does it in two frames out of
  four, and the log then gives the lengths with and without it every second.
- **Engine and performance:** `COROQ_LIGHTING_CORE=1`, off by default and still being measured, gives the lighting
  phase, the longest of a frame, a processor core for itself. A core that runs two threads at once slows both down:
  while the lighting is recorded, the core's other half rests instead of running another thread of the game. Only when
  the lighting is whole, and on a processor whose cores run two threads. The log says how many frames had it and for how
  long.
- **Engine and performance:** `COROQ_LAYER_THREADS_ON=other`, off by default and still being measured: on a processor
  with two L3 domains, the engine's own threads that record for the card, send, land, look through the descriptor heap
  and decode the sound run on the domain the game does not use. The line of the deferred lists says what share of the
  recording began on the game's own domain.
- **Engine and performance:** `COROQ_FED_HEAP_BYTES_APART=1`, off by default and still being measured: where the card's
  memory is open to the processor (Resizable BAR), the threads of the game that write into its graphics memory at the
  same moment wait for each other only for the same 128 bytes, no longer for the same 64 KB. Those waits take 6 ms an
  image over all the threads in the city, and 8 on the fast road.
- **Engine and performance:** `COROQ_JOB_PRIORITY=2`, off by default and still being measured, gives the thirteen
  threads of the game's update the priority the game asks for them. The engine holds them at the normal one, below the
  threads that record the frame, so one that wakes waits until a processor is free. From -1 to 2.
- **Engine and performance:** `COROQ_UPLOADS_IN_CALL=1`, for trials: the streamed textures, and the textures the game
  writes itself, go to the card in the same call as the lists that follow them, as long as the card still works on
  earlier ones. They took a call and a signal of their own, 4 to 6 per frame. The order of the lists does not change.
  The log says how many joined. Off for everyone.
- **Engine and performance:** `COROQ_GPU_PROFILE=pixel` tells the draws' time by pixel program: it times the long runs
  of draws one by one and one in sixteen of the short ones, so that it slows the card little (`COROQ_GPU_PROFILE_US`:
  from how many microseconds a run is long, 10 by default). The measure of the card's work also says how many of the ray
  tracing structures the game's files hold ready made, and how many calls build behind a wait of their own.
- **Engine and performance:** `COROQ_STORAGE_HELPERS=1`, for trials, on a PC with more than twelve threads and 24 GB of
  memory or less, such as eight cores with 16 GB: when many of the game's file reads wait, up to four more workers of
  low priority join the four that serve them today. The number was held back by the memory alone, and four more keep 32
  MB at most. Off for everyone.
- **Engine and performance:** The crash report and the log say which of the game's scripts was running, by its number
  and its place in it, with the scripts that had called it. The report also counts the reads that got 0 before the crash
  and the script calls that ended. The number is the same for every player.
- **Memory and streaming:** `COROQ_ALIAS_KEEPERS_SHARE=1`, off by default and still being measured: where the pictures
  the game draws in turn share the card's memory page by page, those it goes on with later share it too. Each keeps what
  it holds until a picture that covers it whole is drawn over it, as on the console. Without it, each has memory of its
  own, 831 MB in all on a simulated 8 GB card. `2` lets in those that another picture covers in part as well. The log
  counts how often the game finds them as it left them.
- **Upscaling and frame generation:** `COROQ_FG_REFLEX_MARKERS=1`, for trials on NVIDIA cards: while the engine shows
  generated pictures from a thread of its own, Reflex is told that a frame is presented when it is handed to that
  thread, and that the presents made there are out of band, as NVIDIA's documentation asks of frame generation. The
  driver saw two presents for one update of the game before, and held the update back for less than a millisecond: less
  delay is expected, and fewer images. Off for everyone.
- **Diagnostics:** `COROQ_D3D12_WARP_DLL=<file>`, for tests only, takes the software card of `COROQ_D3D12_WARP=1` from
  that file, such as the newer one Microsoft publishes apart from Windows.
- **Diagnostics:** With ray tracing on, the log says how many instances of the game's scenes name a structure the engine
  does not hold, so that no ray meets them: at the first one, then each time their number has doubled. They were counted
  in the engines for tests only (`COROQ_RT_UNHELD_BOTTOMS=0`: not counted).
- **Diagnostics:** Every ten seconds the log says how many times the game mapped pages of its memory, how many pages and
  for how long, with the pages of its render targets apart.
- **Diagnostics:** The log counts the pieces of geometry whose bytes could not go to the card for want of memory, and
  tells a new piece, which the game then reads from its own memory, from one that keeps its old bytes on the card.
- **Diagnostics:** `COROQ_TURNS=<switch>:7` turns a switch on for seven seconds of a measured flight, then off for
  seven, and so on, so that one run of the benchmark compares both. `<switch>:2f` does it every two frames, which tells
  a much smaller difference, and several switches can take turns in the same run (`COROQ_TURNS=<one>:2f,<other>:4f`).
  Only switches that can change while the game runs take part: `COROQ_PHASE_FILL`, `COROQ_LIGHTING_SPLIT`,
  `COROQ_RECORDER_PRIORITY`, `COROQ_JOB_PRIORITY`, `COROQ_FED_HEAP_BYTES_APART`, `COROQ_LAYER_THREADS_ON` and
  `COROQ_SEND_EARLY` do, and `COROQ_TICK_PACE`, `COROQ_RR_HIT_WATER` and `COROQ_REFLEX_CPU_SLEEP` (back to `auto`
  between its turns) by seconds only. The file of `COROQ_FRAME_CHAIN` gives the number of each frame, from which the
  turns follow.
- **Diagnostics:** With `COROQ_FRAME_LATENCY_STATS=1`, the log says every second how long an image takes from the start
  of its update to its end on the card, generated pictures included, by the engine's own timestamps: on every card,
  where only NVIDIA's driver told it before.
- **Diagnostics:** With `COROQ_SUBMIT_STAGES=1`, the line of a frame spike also says what the game's submissions did in
  that frame, stage by stage, how long they waited for the card, for a lock or for the heap pass, and how long the
  thread that presents really ran.
- **Diagnostics:** The line of a frame spike says how long the heap pass took in that frame, the look at the buffer
  descriptors that changed before the first list of a frame uses them: how many it looked at, how long it waited for the
  threads that help it, and how long a submission waited for its end. The line of that pass every five seconds gives the
  longest one, and `COROQ_FRAME_CHAIN` tells it apart.
- **Diagnostics:** The file of `COROQ_FRAME_CHAIN` names each of the game's own jobs that lasts 10 microseconds or more
  by its function, with its thread and its time, and counts the shorter ones: it tells which of them the game's update
  waited for (`COROQ_FRAME_CHAIN_JOBS_US=<microseconds>`, 0: no job). The file goes up to 3 GB instead of 1.
- **Diagnostics:** `COROQ_CPU_SAMPLER_TIMES=<file>`, with `COROQ_CPU_SAMPLER=1`, writes every look at a thread there,
  with its time and its thread. Laid over the file of `COROQ_FRAME_CHAIN`, which now names the threads, it tells what
  the game runs while a frame waits for it, and no longer only what it runs in all.
- **Diagnostics:** `COROQ_GPU_UPLOAD_HEAPS=none`, for tests, plays as on a Windows before 11 24H2, where programs have
  no memory of the card that the processor writes in place.
- **Diagnostics:** `COROQ_DSTORAGE_RECORD=<file>`, for tests only: every request of the game's file reader goes to this
  file, with its queue, its class and its sizes, when it was sent, read and done, when the game first asked whether it
  was ready, and the processor time it took. 48 bytes a line, about 1 MB per second on a fast road. Nothing is written
  without it.
- **Diagnostics:** `COROQ_LIGHTING_PROF=1`, while the lighting or phase 11 runs in parts, also says what each part waits
  for: the call of the game it waits in, the name or the table awaited and the part that gives it, the longest waits
  first, with their times. The line of the lighting ends with the time from its first part's start to its last one's
  end.
- **Diagnostics:** `COROQ_POPULATION_WATCH=1` writes one line a second on what lets the game bring vehicles in or keeps
  them out: the conditions it checks, the vehicle models it has loaded and wants, the memory it counts for them, its
  texture jobs, and the reads waiting and running in each group of its storage queues. When its models stop arriving for
  0.6 s, it also notes where each of the game's threads stands, then again when they come back. The game's memory is
  only read, in the one build whose addresses are known. Off by default, and nothing is read then.
- **Diagnostics:** `COROQ_HEAP_SITES=<file>` tells which part of the engine holds its memory. One block in 256 KB asked
  for is looked at, and every ten seconds the file gets what each place in the program holds and has asked for since the
  start. The memory the game takes from its own heaps is told apart. Nothing is counted without it.

### Changed

- **Launcher:** The look at the prepared shaders before each start reads its two lists on up to eight threads instead of
  one. They took 1.9 seconds of the 3 it lasts on a Ryzen with 16 cores; in a trial there, eight threads read them in
  0.4 (`COROQ_PRECOMPILE_READ_THREADS=1`: as before).
- **Engine and performance:** Once Windows takes long to free the memory the game lets go of, as on a card that is full,
  small batches are freed on a thread of their own too, for 10 seconds. They used to hold up the thread that follows the
  card's work, for 70 to 90 ms at the worst (`COROQ_SLOW_DROPS_APART=0`: only batches of 256 objects or more).
- **Engine and performance:** On cards under 7 GB, the memory through which the game's data goes to the card stays in
  the PC. With Resizable BAR the driver could put 2 GB of it on the card, taken from the game's share. What draws read
  again and again stays where it was. The log says at the start where the driver puts it (`COROQ_UPLOADS_IN_PC=0`: where
  the driver likes; `=1`: in the PC on every card).
- **Engine and performance:** The game starts sooner: before it makes the game's tables larger, the engine searches the
  game's code for everything that names them, which took 0.8 to 1 second at every start. It now looks at 32 places at a
  time instead of one and finds the same places, in a seventh of the time on the game's own code.
- **Engine and performance:** The check, at every start, that no branch of the game lands inside code the engine
  replaces now reads only the functions that could hold one, instead of all of the game's 299,257: 0.14 second instead
  of 0.47 in a trial on the game's own code.
- **Picture:** With DLSS Ray Reconstruction, off by default, the water is given the distance of what its reflections
  show if `COROQ_RR_HIT_WATER=1` asks for it, read where the game works it out. It has none otherwise, as before, so a
  reflection passes for something painted on the water, which slides and blurs as the camera moves. It stays off until
  it has been looked at in the game.
- **Memory and streaming:** While Windows makes the page file larger ahead of need, half of the memory that was left
  stays free for the game. Windows used to grant the request with next to nothing left over, and a program beside it
  then waited 0.3 to 0.8 seconds for memory of its own in 4 trials out of 25. In those trials the request was also over
  sooner, in 0.2 seconds instead of 0.8; in the game it takes as long as before (`COROQ_PAGE_FILE_ASIDE=0`: as before).
- **Memory and streaming:** Once Windows has made the page file larger, memory the game gives back is held for it, so
  that Windows keeps the file as it is. It used to make it small again, and had to be asked once more at the next rise
  (`COROQ_PAGE_FILE_KEEP=0`: as before).
- **Memory and streaming:** The memory of the PC that holds data on its way to the card goes back as soon as the card
  has copied it. It used to wait for everything else let go, some of it slow to free, and for the lists the game was
  still recording: on a full card gigabytes of it piled up, and the game stood while more was made
  (`COROQ_UPLOADS_BACK_FIRST=0`: as before).
- **Memory and streaming:** When the game has to wait for more upload memory, the piece made for it is 32 MB instead of
  128 MB, and past 1 GB of it more is still made ahead, where the game then waited for every one: 75 to 120 ms each on a
  full card (`COROQ_UPLOAD_HEAPS_SMALL=0`: as before).
- **Memory and streaming:** A small texture that finds no room on the card is placed in heaps it shares with others in
  the PC's memory, where each used to be made alone: on a full card that took up to 0.65 ms of Windows' time each,
  thousands of times a second, and 64 KB of memory for a few KB of picture (`COROQ_PC_TEXTURE_HEAPS=0`: each alone).
- **Upscaling and frame generation:** With DLSS Ray Reconstruction, the picture's colour is cleaned of what is not a
  number once, by the pass that also limits it, instead of by two passes one after the other. What Ray Reconstruction
  reads is the same to the bit (`COROQ_RR_CLEAN_ONCE=0`: as before).
- **Upscaling and frame generation:** Copies of the picture that nothing has read for 600 frames are given back to the
  card. With DLSS Ray Reconstruction, that is the four copies of the colour its cleaning no longer needs: 53 MB at
  1712x960, 118 MB at 2560x1440.
- **Upscaling and frame generation:** While Coroq generates frames, with DLSS or FSR, the game's update now waits until
  the card is about to need it, on every card. Frames used to queue up in front of the card, and Reflex hardly shortened
  that queue once frames were generated. On a GeForce RTX 5080 at 2560x1440 with DLSS Quality, Ray Reconstruction, DLSS
  5 and frame generation 2x, the game's own picture is on the screen about 70 ms after its update began instead of 92 in
  the city, and about 80 instead of 98 on a fast road, for about half a frame per second less out of 40. The wait is the
  same on AMD and Intel cards, but nobody has played it there yet: its effect was measured on that NVIDIA card alone.
  The performance panel (F9) then names Coroq. Reflex stays on, and is alone again without generated frames; Anti-Lag 2
  and XeLL keep their place where the driver took them. As was already so for Reflex, low latency set to Off changes
  nothing to it while frames are generated (`COROQ_TICK_PACE=0`: no such wait; `1`: with or without generated frames).
- **Upscaling and frame generation:** DLSS 5 plans the memory that its model was measured to take on a GeForce RTX 5080:
  270 MB at 1080p, 387 at 1440p, 720 at 4K, about 150 less than before at each size. It fits a little more often on a
  card that is nearly full, and the launcher shows the right figure (`COROQ_DLSS_NR_SPARE_MB=150`: about as before).

### Fixed

- **Launcher and in-game menu:** Both menus tell the render size the game takes, for every mode, percentage and scale.
  On a screen of 1080 lines, the launcher gave 640x352 for Ultra Performance, where the game draws 640x368. With
  upscaling off, F10 gave 1706x960 for an output of 2560x1440, where it draws 1712x960.
- **Launcher and in-game menu:** Frame Warp is told by what it changes for the player, the last session and the next
  launch are named the same way everywhere, and the help of the game's anti-aliasing says that 0 turns it off, in the
  nine languages.
- **Launcher and in-game menu:** With upscaling off and frame generation on, an upscaler still runs at the game's own
  render size. F10 called it DLSS on every card, and the launcher FSR on an Intel Arc that runs XeSS. Both name the one
  that runs.
- **Launcher:** Skipping the setup of the first start left the game as a Series X, without the preset and the texture
  memory advised for the PC: only the page about this PC wrote them. They are now written when the setup is skipped, or
  as soon as the graphics card is read, once, as long as nothing was picked in between. A launcher already installed
  keeps its settings (`COROQ_SKIPPED_ADVICE=0`: as before).
- **Launcher:** When an antivirus stops an update while its files are unpacked, or takes one of them away, the launcher
  tries once more, then waits for Check now. It used to start over at every check, every ten minutes.
- **Launcher:** A language chosen in the game's menu is taken at the end of the game even when the launcher's window
  shows another game. It was taken at the next start of the launcher only.
- **Launcher:** Turning the wheel to read on after a choice in a list could change that choice again without a word, and
  so could a letter typed. The wheel now moves the page, and a letter opens the list on the choice it begins, for Enter.
- **Launcher:** In the windows that open over a page, a row under the pointer and an open fold keep their rounded
  corners on both sides. They were cut straight at the edge of the part that scrolls.
- **Launcher:** In the log window, the dot of a game in progress is green, as in the list of games, and the one of a
  game being prepared is orange. In the light theme, the first one looked like an error.
- **Launcher:** The two lines of the title of an agent's request no longer touch each other.
- **Launcher:** A search in the settings that finds nothing says so in the middle of the page, as the one in a game's
  settings does. The words were small, in a corner of an empty page.
- **Launcher:** Once the page file is back in the hands of Windows, the notice says what the restart is for: the change
  of the page file.
- **Launcher:** The button beside a full disk says that it opens the folder. It spoke of "its location" without saying
  whose.
- **In-game menu:** F10 shows whether Frame Warp works in the game. It stops while the menu is open, so the menu always
  said that it was paused.
- **In-game menu:** PS5 Pro stays in the presets of a Series S, dimmed, and says to choose Series X under Console first.
  It used to leave the list without a word.
- **In-game menu:** On an RTX 40, F10 names its own row to go past two pictures, and sends to the launcher only when the
  unlock was not loaded.
- **In-game menu:** When DLSS 5 pauses, F10 names the right cause. It said that the card's memory was full even when
  other programs held it, or when another program or a low clock slowed the card down. Windows' counters now tell
  whether the model's memory left the card (`COROQ_MOVED_BY_KERNEL=0`: not read, as before).
- **In-game menu:** With upscaling off, the size of each of the game's scales is written beside it, as in the launcher.
- **In-game menu:** A long search keeps its end in sight while it is typed, a number of megabytes stays on one line with
  its unit, and a long value is no longer cut beside a short name.
- **Engine and performance:** What Coroq clears on the card, small copies and textures the game takes into use again,
  gets zeros that Coroq wrote itself. They came from new memory of the card, which is clean almost always, not always.
- **Engine and performance:** The log said what the engine was doing during a stop only when the stop lasted less than
  two seconds. The longest ones, such as a change of DLSS mode that took 2.5 seconds, had no such line. They have it
  now.
- **Engine and performance:** While a change of mode has the game make its render targets again, the game gives each its
  memory 64 KB at a time: 30,000 to 54,000 calls at 1440p, depending on the mode. It is given in one call for each
  target now, 640 in all, with the same pages (`COROQ_TARGET_LAYOUT=0`: as before).
- **Engine and performance:** When one of the game's scripts read through an empty pointer, its whole call ended there:
  the game went on, but the mission it ran could stay where it was. The read now gives 0, what the game's own scripts
  get past the end of a list, and the script goes on. When the same read comes back without a pause, or for a second
  without a new picture, it is a loop and the call ends as before (`COROQ_SCRIPT_SKIP=0`: it ends at the first read).
- **Engine and performance:** When a call of one of the game's scripts ended on a fault, what it had taken was not given
  back. After enough of them the game stopped by itself, and a script whose action had run the faulty one could ask for
  that action again for ever. Such a call now ends the way the game ends one, with 0 as its answer
  (`COROQ_SCRIPT_SKIP=0`: as before).
- **Picture:** With DLSS Ray Reconstruction and the game's own reflection denoisers stripped (off by default), missing a
  few pictures showed four or five of them with unfiltered reflections. The game's denoisers now come back at the third
  picture in a row made from older guides, before Super Resolution takes over, or at its first picture
  (`COROQ_RR_DENOISERS_EARLY=0`: after its first four, as before).
- **Memory and streaming:** When the memory that sends a new piece of geometry to the card runs out, the game draws it
  from its own memory. It used to draw what the piece's place on the card held before, another piece as a rule.
- **Memory and streaming:** `COROQ_ALIAS_TILES=1`, for trials, turned its memory pages down where they would have taken
  less than blocks: the buffers that blocks keep apart were left out of the comparison. At 960x540, blocks were said to
  take 543 MB, took 838 MB, and 702 MB of pages were not used.
- **Upscaling and frame generation:** XeSS, the upscaler Auto takes on Intel Arc, had its programs built at the first
  picture of the world, and the game stood still until Intel's runtime was done. They are now built during the loading,
  off the game's threads. If the world comes first, the loading picture stays up until they are ready, and no picture
  waits for them for more than half a second (`COROQ_XESS_AHEAD=0`: built at the first picture that needs them).
- **Upscaling and frame generation:** A change of DLSS, FSR or XeSS mode while playing stopped the picture for 0.9 to
  2.5 seconds, then shook it for up to ten more. The old render targets, over 1 GB of them, stayed on the card for 120
  images beside the new ones, and a full card then moved some of its memory to the PC's. They now go once the card is
  done with them, 0.8 to 1.9 seconds after the change (`COROQ_RESET_HOLD_FRAMES=120`: held as before;
  `COROQ_QUICK_RESET=0`: every step of the change as before). With this and the fixes below, eight changes in a row on
  an RTX 5080 at 1440p stopped the picture for 0.6 to 1.2 seconds each, with six jolts at worst in the ten seconds
  after.
- **Upscaling and frame generation:** With little room left on the card, a change of mode waited 1.2 seconds, let go of
  the textures kept in case they come back, then read them again over the next seconds. It counted all the new render
  targets on top of the old ones. It counts what the new ones add to them now, and when that fits it begins at once and
  keeps the textures.
- **Upscaling and frame generation:** DLSS 5 loaded its model again after each change of DLSS mode, with a pause of 0.1
  to 0.4 seconds. The model depends on the size of the screen and not on the mode, so it stays, and only its history
  starts anew.
- **Upscaling and frame generation:** After a change of mode, frame generation came back 3 to 10 seconds later and
  paused the picture again for 0.2 to 0.3 seconds, the time to make NVIDIA's part of it for the new size. That part is
  made during the change itself, and so is AMD's.
- **Upscaling and frame generation:** Eleven seconds after a change of mode, the log says in one line how long the
  picture stood still and how many jolts of more than 50 ms followed.
- **Command line and MCP:** Frame Warp is among what waits for the next start when another program presents the game,
  and a sweep of the generators leaves XeSS out with Frame Warp on, and says why.
- **Command line and MCP:** `coroq-cli profile list` names the files of `agent\profiles` that cannot be used, and why.
  It left them out without a word.
- **Diagnostics:** The log gave the memory of the whole program as that of the engine's own heap. It now gives what the
  heap itself takes from Windows.

## [1.4.0] - 2026-12-23

A faster game, DLSS 5 on RTX 40 cards as an experiment, the first start on an RTX 50 without its long freeze, the same
settings in the launcher, in F10 and in the game's own menu, and fixes for Radeon, Arc, laptops and PCs with 16 GB of
memory. Shaders prepared with 1.3 stay ready.

Without upscaling (output of 2560x1440, the game's own scale) on a GeForce RTX 5080 and a Ryzen 9 9950X3D, on the same
flights, the city went from 54 to 59 images per second and the fast road from 47 to 52.

### Added

- **Diagnostics:** When the graphics card is lost, the report also gives the queue that presents the pictures: its last
  signal, its last wait and where its fence stood, and what the game's queue was told to wait for from it.
- **Diagnostics:** `COROQ_CARD_HELD=30`, off by default: when one of the card's queues has had work for 30 milliseconds and
  does not move, the log says at once where each queue stands and which fences it still waits for, then how long it
  lasted. A picture that stays on the screen too long can then be told from a card that has nothing left to do.
- **Launcher:** Settings › This PC says when wire fences, foliage and some surfaces are still missing on the card, as on
  an Intel Arc A380 or A750, which cannot run the programs that draw them. The diagnostic report says it too.
- **Launcher:** When FSR 4 is chosen on a Radeon card before the RX 9000 and the game stops before the world, or within
  a minute of entering it, the next start goes back to Auto, which runs FSR 3.1 there. The launcher says so after the
  stop and beside the setting, with a button to turn FSR 4 back on (`COROQ_FSR_VERSION=4`: never changed).
- **Launcher:** The benchmark notes the clocks of AMD and Intel cards too, in the conditions of a run and in
  `gpu-clocks.csv`. It did so for GeForce cards only (`COROQ_GPU_LOAD_WINDOWS=0`: nothing from Windows).
- **Launcher:** The checks of this PC say when Windows' power mode holds the processor back. Best power efficiency and
  Energy saver slow a laptop down even when it is plugged in, and nothing said so. A button opens Windows' page; Coroq
  never changes the mode. `coroq-cli doctor` and the checks given to an AI agent have the same line, and
  `coroq-cli config` gives the mode. Before Windows 10 1809, which cannot tell it, nothing shows.
- **Launcher:** With two graphics cards, the checks of this PC say when the main screen is plugged into the one that
  does not run the game. Windows then copies every picture from one card to the other. For a screen on a cable it is a
  warning, which says where to plug it; for a laptop's own screen, usual there, a plain line. `coroq-cli doctor` and the
  copied report say it too.
- **In-game menu:** On an AMD card, the low latency row says when the driver holds the game for 8 ms or more at nearly
  every picture, as its own Anti-Lag does, and that Anti-Lag 2 takes its place. The log says it too
  (`COROQ_ANTILAG2_STATUS=0`: nothing in the menu).
- **In-game menu:** The performance panel (F9) shows the temperature and the clock of AMD and Intel cards too, as their
  driver gives them to Windows. Only GeForce cards had them (`COROQ_GPU_LOAD_WINDOWS=0`: nothing from Windows).
- **Engine and performance:** `COROQ_TICK_PACE=1`, for trials: the engine's own low latency wait, the same on every
  card. Reflex waits for the start of an image's first list, and the card then runs out of work before the long ones
  come. This one counts all the lists of an image, holds the game's next update back by what was waiting for nothing,
  and gives time back as soon as the card has none. `COROQ_TICK_PACE_IDLE_US` is how long the card may then go without
  work in an image: 150 microseconds, or more for less delay and slightly fewer images. The log says how long it waited.
  Off for everyone.
- **Engine and performance:** When the game uses its asynchronous compute queue, the log says how many lists it sends
  there per frame, how long they run on the card and how much of that time the graphics queue works too
  (`COROQ_GPU_TIMING=0`: no line).
- **Engine and performance:** The measure of the card's work (`COROQ_GPU_PROFILE`) also gives it by the title's phase
  and by family of passes, with the draws, dispatches and waiting barriers of each, the title's copies, clears and
  resolves and the layer's clamps of indirect records apart, and the time between two lists. A third way,
  `COROQ_GPU_PROFILE=barriers`, marks only the barriers: how long the card stands between two passes, by what the
  barrier there waits for, and how long the work between two barriers is. With it, or with `COROQ_CARD_TIMES=1`, the log
  says how long the graphics and the compute queues ran at once, and gives the card's frequencies, power and
  temperature, which `COROQ_CARD_MHZ=1` gives alone. The programs the game makes for each material of what its rays hit
  count as one family. The ray tracing structures are told apart by level, with how many the card builds and updates per
  frame, their triangles and instances, and how often programs read each top level. The time a queue stands with work
  sent and not begun is told by what it waits for: the copy queue, the other queue or a fetch. The textures that are
  written and never read are listed. Nothing of it runs without these switches.
- **Engine and performance:** The log says which power mode Windows is in and whether the PC is plugged in, at the start
  and each time the mode changes, so that a laptop held back by Windows no longer looks like a slow engine.
- **Engine and performance:** Once a minute, the log says how fast the processor ran against its rated speed, how busy
  it was, and whether the PC held it back. A laptop often slows its processor down once the graphics card works too
  (`COROQ_PROCESSOR_SPEED_LOG=0`: no line).
- **Engine and performance:** `COROQ_SPLIT_PROOF=1`, off by default, checks during play that the lighting phase and
  phase 11 draw the same in parts as whole. Whole phases and parts take turns, a few frames each; what every draw and
  every computation reads is compared between the two, in the game's own order. Every 20 seconds, the log says that no
  order changed, or names the part, the place and what was read out of turn. The game runs slower meanwhile.
  `COROQ_SPLIT_PROOF=times` only gives the time each step of the two phases takes.
- **Engine and performance:** With one of these measures, or with `COROQ_DRAW_RUNS=1`, the log counts the draws by what
  is set between one and the next: nothing, views, tables, states or another pipeline. It tells how many could go to the
  card together (`COROQ_DRAW_RUNS=0`: not counted).
- **Engine and performance:** The log tells every five seconds, in every run, how many times per frame the engine hands
  lists to the graphics card, on which of its queues, how often one queue waits for the other, and why.
- **Engine and performance:** `COROQ_KEEP_TITLE_SCOPE=1`, off by default, for cards of more than 12 GB: a texture the
  game takes into use waits only for the work the game names, as on the console and as on smaller cards. The layer made
  it wait for everything before it, since its own copy keeps its contents. The log now counts the barriers that wait for
  that reason alone.
- **Engine and performance:** `COROQ_ASYNC_COMPUTE=1`, off by default and still being measured: the compute lists the
  game sends to its asynchronous queue run on the card's own compute queue, beside the graphics queue. Before, nearly
  all of them went back to a graphics queue, one at a time. A step that needs the graphics queue goes there and comes
  back, in the game's order, and the log counts those steps. A card without such a queue keeps the graphics one.
- **Engine and performance:** With `COROQ_CARD_TIMES=1`, the log says how many entries of the tables' lists no shader
  had read when their list was given up for another.
- **Engine and performance:** With `COROQ_DESC_CENSUS=1`, the log says how many bundles and lists of views have a
  content already made before, by which list and how long ago, and what changes from a bundle to the next of the same
  program.
- **Engine and performance:** `COROQ_DRIVER_TRAINING=1`, off by default and still being measured: a graphics driver can
  watch the game's shaders while they run and make faster versions of them on the processor. NVIDIA's stops by itself
  where it fears for the frame rate. With this switch, Direct3D asks the driver to keep going until it has done, except
  when Windows is short of memory. The log says when the driver wants more frames for that and when it has enough.
  `COROQ_DRIVER_TRAINING=menus` lets it go on only in the menus and while the world loads; `=ask` only asks it.
- **Engine and performance:** `COROQ_FRAME_CHAIN=1`, off by default, writes in the log every 5 seconds what the pictures
  waited for: the game's update, each phase of the rendering, the submissions, the card or the pace, with its time and
  the share of the pictures it held. With a path instead of 1, every event goes to that file too.
- **Engine and performance:** With Reflex on Auto, the log says every 5 seconds how long a picture takes from the start
  of its update to the end of its work on the graphics card, with the driver's sleep and without it.
- **Engine and performance:** The log says every 5 seconds how long the game's submissions stood because the card
  already had 256 command lists before it, how many lists it had at most, and how long a submission waited for another
  thread's to end. `COROQ_FRAME_CHAIN=1` gives the same waits image by image, and how long the card had no work
  meanwhile.
- **Engine and performance:** `COROQ_REFLEX_MIN_QUEUE=1`, off by default, asks NVIDIA's driver to time its sleep on
  every part of a picture sent to the card, not on the first alone. The card then keeps working in the middle of a
  picture. For tests: it may become the default once it is measured in the game.
- **Engine and performance:** With `COROQ_REFLEX_MIN_QUEUE=1` or `COROQ_REFLEX_SLEEP_COST=1`, the low latency mode
  pauses for a while where the driver's sleep leaves the graphics card without work for a tenth of the time or more. It
  is there for a driver that does not follow the first setting: the frame rate goes up, and a picture can take 6 to 30
  ms more to reach the screen. The mode stays while frames are generated, under a frame rate limit that holds, and where
  its sleep is too short to be the cause (`COROQ_REFLEX_SLEEP_COST=0`: never).
- **Engine and performance:** `COROQ_PHASE_PICK_US` sets from how many microseconds of work a recording thread back for
  more takes the heaviest phase left instead of the next one: 3000 as before when it is not set. For tests: 1200 should
  shorten the end of the recording when the lighting is in parts.
- **Engine and performance:** `COROQ_SUBRENDER_WORKERS` also takes 9 and 10: nine or ten threads record the frame, for a
  measure on processors with many cores. Unset, nothing changes: eight at most.
- **Engine and performance:** A test, off by default: a heap of the card's memory made on one of the game's threads is
  given at once, and the card waits until it is ready in the thread's stead (`COROQ_HEAPS_READY_LATER=1`).
- **Engine and performance:** The log counts the texture data sent to the card and says how much of it was for a detail
  that was never shown, one line every 30 seconds at most.
- **Engine and performance:** The log says once a minute which depth textures the game's compute programs write, and how
  often each is copied to and from the colour texture that stands in for it.
- **Upscaling and frame generation:** DLSS 5 on RTX 40 cards, experimental, off by default and unofficial: NVIDIA only
  offers it on RTX 50 so far. NVIDIA's signed file and the driver are not changed. Once the file is checked by size,
  SHA-256 and signature, the engine opens it to the card in its own memory, and the driver's own compiler makes the
  model's kernels for the card at each start, on a few threads beside the loading. A file that is not the one Coroq
  ships is left alone, and where NVIDIA's own copy accepts the card, that one runs and nothing is unlocked. Turned on
  while playing, it starts at the next launch. F10 says why when it cannot run. RTX 20 and 30 stay without it: they do
  not compute in FP8, the format of the model (`COROQ_DLSS_NR_RTX40=0`: RTX 50 only).
- **Diagnostics:** `COROQ_CARD_AS=<card>`, for tests only: the graphics card, or Windows' software one, answers Direct3D
  12 as one of 24 others would, from `gtx1060` to `140v`, and refuses what that card would refuse. The log says at the
  start that the card is simulated. The speed, the driver and the makers' libraries stay those of the real card.
- **Diagnostics:** `COROQ_HOST_DEVICE=0` and `COROQ_D3D12_WARP=1`, for tests only: the engine opens no graphics card, or
  Windows' software one and no other. The log says at the start which of the two is set.
- **Diagnostics:** On a PC with several graphics cards, `COROQ_ADAPTER` also takes one by its number, as in
  `COROQ_ADAPTER=1002:73ff`. If that card cannot run the game, the usual one is taken and the log says so. `default`
  still takes Windows' own choice.
- **Diagnostics:** `COROQ_RAM_EMULATE_MB=<MB>`, for tests only, counts everywhere: the readers of the game's files, the
  decompression cache, the spare memory and the preparation of the shaders follow it too, where only the memory limits
  and the compilers did. The memory seen free no longer falls to nothing once in the city: a PC of 16 GB that runs well
  keeps about 1 GB there (`COROQ_RAM_EMULATE_FREE_MB`). The log says at the start that the memory is simulated.
- **Diagnostics:** `COROQ_CPU_AS=<processor>`, for tests only: the engine counts its threads as on a smaller processor,
  told by its cores and its threads (`4c8t`, `8c8t`, or `6p8e2l22t` for fast, efficient and low-power cores), and runs
  on that many of this PC's processors alone. The log says at the start that the processor is simulated. The clock, the
  caches, the power limit and the number of the driver's own threads stay those of the real one.
- **Diagnostics:** The log gives the real size of the small copies of the game's memory (1 MB or less) next to the
  memory they take on the card, where each one starts on a page of 64 KB.
- **Diagnostics:** `COROQ_BENCH_SHOTS_BURST=16` keeps the sixteen rendered pictures that follow each picture taken by
  the benchmark, full size and without loss, in `shots/burst` of the run's folder, to look for what flickers in them.
  They are written once the flight is over. Off by default.
- **Diagnostics:** `COROQ_BENCH_FLICKER=1` looks for flicker during the whole of each flight of the benchmark. Every
  rendered picture, reduced eight times, is compared with the one before and the one after. The log says how much of a
  picture changes for that picture alone, `shots/flicker.csv` says it for each picture, and `shots/flicker` holds the
  worst ones beside their neighbours. Off by default.
- **Memory and streaming:** `COROQ_ALIAS_TILES=1` lets the pictures the game draws in turn in the same memory share the
  card's memory page by page (64 KB), as on the console, instead of block by block, wherever that takes less. Off by
  default until it has been played on a real card.
- **Memory and streaming:** `COROQ_PC_GEOMETRY_BACK=1` lets streamed geometry that went to the PC's memory because the
  card was full come back once there is room for it, the most used first, and textures kept for later give way to it. Off
  by default.
- **Memory and streaming:** `COROQ_EVACUATION_EVERY_MS` sets the time, in milliseconds, between two passes that empty the
  nearly empty blocks of streamed textures, while something waits in the PC's memory for room on the card. A second by
  default, on every card.

### Changed

- **Launcher and in-game menu:** On a card with 6 GB, a new game starts with the Performance preset, an output of 1080
  lines at most and textures two levels down, and frame generation is not proposed: such a card has no memory left for
  it. The launcher says so at the first start, and F10 marks the same preset for this PC. A game already set up keeps
  its settings, and all of them can be changed (`COROQ_SIX_GB_CARD=0`: the settings of an 8 GB card).
- **Launcher and in-game menu:** An upscaling mode left alone, or put back to its default, is now the one advised for
  the graphics card, in the launcher, in F10 and in the picture. It was Quality on every card (`COROQ_MODE_ADVISED=0`).
- **Launcher and in-game menu:** The brightness set on the game's own Settings page and the one of F10 are now one
  setting, and so are the three HDR sliders: the last choice wins, whichever menu made it, and it is kept for the next
  start. Before, a brightness chosen in F10 or in the launcher came back as soon as the game's slider moved
  (`COROQ_TITLE_MENU_PICKS=0`: as before).
- **Launcher:** The GTX 1060, GTX 1660, RX 5600 XT and Arc A380 have a speed estimate of their own for the recommended
  settings, worked out from public rankings against the RTX 2060. They were counted as unknown cards.
- **In-game menu:** On the Overlay page too, hold C, or LT on a controller, to see the game: the F9 panel shows at its
  place and in its size while you change them.
- **Engine and performance:** What a draw binds to its root signature is recorded in one go, at the end of its binding,
  where each argument was recorded alone. The 17 arguments of a draw in a dense street take 0.29 µs of the processor
  instead of 0.73 (`COROQ_ROOT_ARGUMENTS_TOGETHER=0`).
- **Engine and performance:** Where a raw view starts within its 16 bytes is written once, with the list of a table's
  views, where every draw that read the list went through all of it to look for it (`COROQ_TABLE_SHIFTS_KEPT=0`).
- **Engine and performance:** The lists of the tables' views take their upload memory 4 KB at a time, where each of
  about 8,500 a frame asked for its own (`COROQ_TABLE_LISTS_ROOM=0`).
- **Engine and performance:** An entry of a table's list is named from the 32 bytes the game wrote for it, when they say
  enough, as they nearly always do. It went through two memos, then opened the view. It is the most repeated step of a
  draw, about 84,000 times a frame in a dense street (`COROQ_ENTRIES_AT_ONCE=0`).
- **Engine and performance:** The list of a table the game fills for one draw is made in one pass over the table, where
  it was first looked for among the lists already made, mostly in vain (`COROQ_TABLE_LISTS_STRAIGHT=0`).
- **Engine and performance:** What a command list remembers while the game records it goes back to the thread as soon as
  the list is closed, still in the processor's caches for the next one. It stayed with the list until the card had run
  it. The memory of about two frames of lists is freed as well (`COROQ_LIST_ROOM_BY_THREAD=0`).
- **Engine and performance:** The buffers that all recording threads draw from are counted once per command list. Each
  draw counted them, and the eight threads passed the same counter around thousands of times a frame
  (`COROQ_SHARED_COUNTED_ONCE=0`).
- **Engine and performance:** The shift and the address of a view are written to the card's memory only for the slots a
  shader picks by number. They were written for all of them, about 65,000 times a frame
  (`COROQ_REGISTER_SLOTS_UNNOTED=0`).
- **Engine and performance:** With the lighting phase or phase 11 split over several threads (off by default), a part
  waits up to 2 seconds, not 100 ms, for a part no thread has started. When a wait still meets that limit, the phase
  stays whole for the next 600 frames, twice as long each time, then for the session (`COROQ_SPLIT_FALLBACK=0`: the old
  limit, and no whole phase after it).
- **Engine and performance:** `COROQ_QUEUE_WAIT_GPU=1`, off by default: a wait of one of the game's queues for another
  is given to the graphics card even behind the small marks of progress the game writes all along a frame, about fifty
  of them. Before, a single one was enough to keep the wait on the processor.
- **Engine and performance:** With 256 command lists before the graphics card, a call of the game waits once, after all
  its lists and without keeping the other threads from sending theirs (`COROQ_SEND_WAIT_LAST=0`: after each part of the
  call, the others kept out). This matters only when the game uses its second queue, for work done beside the drawing;
  by default everything goes to one queue, from one thread, and nothing changes.
- **Engine and performance:** On a card short of memory, the small copies the game makes each frame go in heaps of 512
  KB instead of 256 KB. Windows then makes these heaps less than half as often, on the game's own threads, for 1 to 2 MB
  more held (`COROQ_SMALL_COPY_HEAP_KIB=256`).
- **Engine and performance:** Reflex on Auto now looks at how long NVIDIA's driver sleeps before each update of the
  game. A sleep of 3 ms or more stays even while the processor limits the frame rate, where it used to come and go: with
  DLSS on Quality, a run without it had 2 to 3 more images per second and 12 to 19 ms more delay. A shorter one steps
  aside there, under a frame rate limit too. Frame generation always keeps it (`COROQ_REFLEX_SLEEP_WORTH=0`: the former
  rule).
- **Picture:** Going through the upscaler's modes has the game make its picture's memory again once, 1.2 seconds after
  the last step, instead of once for each step. On a card with little memory, two in a row held the old, the middle and
  the new one together. A first change still applies at once when the card has room for both
  (`COROQ_UPSCALER_SETTLE_MS`: another wait, 0 for none).
- **Memory and streaming:** On cards under 7 GB, when the game asks for more than the card has, Windows is told to move
  out the copies no longer used first, then the streamed textures, then the geometry and the copies, and only last the
  render targets and the ray tracing structures. These last two were not above the rest there (`COROQ_SIX_GB_CARD=0`:
  the rules of an 8 GB card).
- **Memory and streaming:** On cards under 7 GB, a texture that went to the PC's memory because the card was full comes
  back once there is room for it. It used to stay there, read over the bus, until the game changed its detail
  (`COROQ_PC_TEXTURES_BACK`: 1 on every card, 0 on none).
- **Memory and streaming:** On cards under 7 GB, the second copy of a shadow map, the one shaders write, takes memory
  only while the game writes it and for 10 seconds after. The lamps' shadow maps kept 265 MB of such copies, and at most
  25 of the 312 were used in a picture (`COROQ_TWIN_PAGES`: 1 on every card, 0 on none).
- **Memory and streaming:** Windows is asked for a larger page file before the memory it can still promise runs low, on
  a thread of the engine and only as far as the page file may grow. The layer used to start saving memory while Windows
  still had more to give, and Windows made the page file larger only once a request no longer fitted, which waited for
  it (`COROQ_PAGE_FILE_AHEAD=0`: as before). What a game takes as it starts, 16 to 28 GB by the RAM of the PC, is asked
  for as soon as the engine runs where it lacks, and held until the game takes it (`COROQ_PAGE_FILE_HOLD_MB=0`: not
  held).
- **Memory and streaming:** On cards under 7 GB, the small copies of the game's memory lie on 256 bytes each instead of
  64 KB, where the card allows it. In the city, 6,000 copies took 780 MB for 422 MB of data (`COROQ_TIGHT_COPIES`: 1 on
  every card that can, 0 on none).
- **Upscaling and frame generation:** Frame Warp (experimental, off by default) is offered on every card, AMD, Intel and
  GTX included. The engine has turned the picture with its own pass since 1.2.8, which needs nothing from NVIDIA, but
  F10 and the launcher kept the option for RTX cards. It no longer waits for `nvngx_latewarp.dll` or for Reflex either.
  On an RX 9000 card that starts with it on, FSR 4 generates on the engine's own presenter, the only one Frame Warp
  works with.
- **Intel:** On Arc cards, the passes that pose the characters are sent so that the card can run them side by side. Sent
  the usual way, Intel's driver runs them one after the other, even where nothing makes one wait for another, and a
  street has thousands of them (`COROQ_ARC_DISPATCH_OVERLAP=0`: one after the other; `all`: every compute pass of the
  game, which some Arc cards may not bear).
- **Intel:** On Arc cards, Auto generates frames with XeSS when frame generation is on at the start of the game: up to
  three for each frame drawn, where FSR makes one, and Intel's low latency comes with it. Turned on while playing, FSR
  makes them until the next start, and the menu says so (`COROQ_ARC_XESS_GENERATION=0`: FSR, as before).
- **Diagnostics:** The report (a ZIP) keeps the start of a long log too: its first megabyte, with the settings, the
  card, the driver, the preparation and the upscalers. Only its last 4 MB were kept before. A line between the two says
  how many bytes are left out. What is masked at the end of a log is masked at its start.

### Fixed

- **Launcher and in-game menu:** A GeForce GTX 16 was taken for an RTX 20, whose generation of chip it shares. F10's
  presets chose DLSS, which it cannot run, and F10 and the launcher offered it the unofficial route to DLSS frame
  generation. It is now treated as the cards without RTX: FSR first, and DLSS locked with the reason.
- **Launcher and in-game menu:** The sharpening said that it needs DLSS or FSR, though it works with XeSS too, which an
  Intel Arc takes by default. It now names the three, and the search finds the upscaling by XeSS or Intel.
- **Launcher and in-game menu:** The game's own antialiasing said that DLSS or FSR requires it, also with XeSS chosen.
  It now names the three.
- **Launcher and in-game menu:** On an Intel Arc, XeSS frame generation can be set to ×3 and ×4 before the first game
  that uses it. Until then only ×2 was offered, though Intel's runtime makes up to three frames for each one drawn.
- **Launcher and in-game menu:** The help of Console says that Series S runs at 1080p only on a 16:9 screen, while no
  resolution is chosen.
- **Launcher and in-game menu:** A preset counts the same changed settings in both, goes back to the same values and
  says the same line. One of yours leaves the brightness and the HDR of this screen as they are, and keeps upscaling off
  when it was saved so.
- **Launcher and in-game menu:** The choices of a setting come in the same order in both. DLSS 5 strength and working
  size go from low to high in F10 too, and DLSS 5 style from Natural to Cinematic in the launcher. Console offers Series
  X and Series S: F10 had a third choice that meant Series X.
- **Launcher and in-game menu:** On a Radeon RX 5000 to RX 7000, the launcher said that FSR 4 runs where AMD offers it,
  but Auto keeps FSR 3.1 on these cards. Both menus now say when FSR 4 is available and where to turn it on, and the FSR
  version is asked only on a Radeon: every other card runs FSR 3.1. Frame generation no longer claims to turn Reflex on
  with an AMD or Intel card, and the frame queue limit names Anti-Lag 2 and XeLL beside Reflex.
- **Launcher and in-game menu:** While frames are generated, NVIDIA Reflex no longer offers Off, and F10 says why as the
  launcher does: frame generation keeps it on.
- **Launcher and in-game menu:** Console, on the System page, can be changed in F10. The row was always held in a game
  started by the launcher, and said Series X even in a game running as a Series S. A console chosen in the launcher
  during the game shows in F10 at once, and `coroq-cli settings get` gives the one the game will start on.
- **Launcher and in-game menu:** The search also lists a setting that another one hides, and says which one: “Hidden
  while Upscaling is set to Off.” Opening it goes to that setting.
- **Launcher and in-game menu:** On an AMD or Intel card, the Balanced preset named Anti-Lag 2 or XeLL although the low
  latency of these cards stays off until the player turns it on. It now names it only when it is on.
- **Launcher and in-game menu:** With Frame Warp on, the generator shown is the one that runs. On an RTX 20 or 30, both
  menus still named DLSS and offered ×3 and ×4, where FSR generates, at ×2. XeSS does not generate with Frame Warp
  either: it is no longer offered then, and the row says why.
- **Launcher and in-game menu:** In a game started with frame generation by XeSS, by FSR 4 or by the unofficial DLSS of
  RTX 20 and 30 cards, Frame Warp can only start at the next launch. Both menus said that it applies at once, and it did
  nothing. They now say so, and F10 offers to restart the game, as for the other settings of the next launch.
- **Launcher and in-game menu:** The last line of the F9 panel named Reflex even while it paused so as not to cost
  frames. It is named only while it works, and the help of its row says that it steps aside then.
- **Launcher:** A Radeon older than the RX 5000 (RX 400, RX 500, Vega) and Intel graphics older than Arc lack the
  enhanced barriers of Direct3D 12, which the engine needs, and no driver adds them. The engine told their owners to
  update the driver. It and the launcher now give the real reason, without advice that cannot help. The launcher checks
  this function before the first start too, and after a refused start it no longer lists as missing what the card has.
- **Launcher:** On an Intel Arc, the upscaler on Auto was shown as FSR, with FSR's own rows under it, while the game
  took XeSS. The launcher now names XeSS, as F10 does.
- **Launcher:** Comparing settings knew neither XeSS nor what Auto takes. With an AMD or Intel card, Auto was named TAA
  and its frame generator DLSS, and the second configuration lost frame generation, so the two were not compared alike.
  Auto is now compared as what this card runs, and XeSS and its frame generation can be picked.
- **Launcher:** The results of a benchmark said "Reflex: On" with an AMD or Intel card, which has no Reflex. They now
  name the card's own, AMD Anti-Lag 2 or Intel XeLL, and say whether it was on.
- **Launcher:** On an Intel Arc where XeSS makes the frames, the low latency row said Off while the game had Intel XeLL
  on. It now says On, as F10 does.
- **Launcher:** Motion repair is shown only with the unofficial DLSS frame generation of RTX 20 and 30 cards, the one it
  acts on. Every card had the option, and it did nothing on the others.
- **Launcher:** An integrated chip with less than 512 MB of its own was taken for a card whose memory is not known. The
  Quality preset asked for full textures, and the notes for small cards did not show. It now counts as a small card, as
  in F10.
- **Launcher:** During a benchmark, and when the launcher stays open while playing, its endless animations kept drawing
  behind the game: the launcher took 2 to 3 % of an RTX 5080 all along a benchmark. They now stand still while the game
  draws, unless the launcher is the window in use (`COROQ_LAUNCHER_STILL=0`: as before).
- **Launcher:** Each console keeps its own prepared shaders. Going back to a console already prepared finds it ready;
  before, the launcher asked to prepare it again. The other way round, it could say that everything was ready on the
  console just chosen when only the first one was, and the rest was never prepared: the game then stuttered. A
  preparation under way when the console changes stops, keeps what it made, and goes on for the console chosen. The two
  standard benchmarks run in Series X: when the game is set to Series S and its Series X shaders are not ready, the
  launcher says so before the run (`COROQ_PREP_PER_CONSOLE=0`: one state for both consoles, as before).
- **Launcher:** When a game is set to one console and new games to the other, the streaming memory in the game's
  settings and the default resolution in the comparison of two settings are those of the game's console.
- **Launcher:** With upscaling off, the size the game draws at is the real one: 1712 × 960 for a 2560 × 1440 picture,
  and 2304 × 960 on Series X for 3440 × 1440, no longer 1706 × 960 and 2293 × 960.
- **Launcher:** A screen set below the refresh rate it prefers, such as a laptop's 144 Hz panel left at 60 Hz, is now
  said in the checks of this PC. The check was there, but it asked Windows for something else than that rate, so it
  never showed. The offer to fit a picture larger than the screen now goes by the screen's own size, even when Windows'
  desktop is set larger, and `coroq-cli config` gives that size.
- **Launcher:** A PC counts by the memory installed in it. The graphics of a processor keeps 0.5 to 2 GB of it from
  Windows, and the launcher took what was left for the size of the PC: a laptop of 16 GB was told to get 16 GB and its
  streaming memory was cut to 3,500 MB, and a desktop of 32 GB with a card of 12 GB or more was given Series S for want
  of memory. The streaming memory comes back by itself where the player never chose it. When more than 3 GB are kept,
  what Windows can use still counts (`COROQ_INSTALLED_MEMORY=0`: always, as before).
- **Launcher:** For a Radeon RX 5000 without Resizable BAR, Settings › This PC said that the card does not support it.
  AMD's driver has supported it since version 21.9.1, of 2021. The page now says how to turn it on.
- **Launcher:** `coroq-cli settings` lists, shows and changes every setting of the game pages, not only the first
  hundred: aspect ratio, HDR, sound, texture budget, sharpness, lighting switches. `key=default` puts one back, a game
  under way takes the change at once (`COROQ_CLI_WHILE_PLAYING=0`), and a reset keeps your console, screen and sound
  device.
- **Launcher:** `coroq-cli` says when the settings file is held by another program instead of taking it for a missing
  one.
- **Launcher:** Choosing a wide monitor in the list no longer sets the aspect ratio to 16:9: without a choice the
  picture takes the shape of the screen, as at a first start.
- **Launcher:** The upscaling modes, Dynamic frame generation, the unlocking of multiple frame generation and the reason
  given to a card without ray tracing are named as in the game's menu.
- **Launcher:** On an NVIDIA card the shaders are prepared again when Coroq runs from another folder, a ZIP unpacked
  elsewhere for instance. Windows keeps the driver's work for each folder: the launcher said they were ready, and the
  first game then took about 1,000 seconds of processor time to make them (`COROQ_PREP_PER_FOLDER=0`: as before).
- **Launcher:** A settings file is replaced in one step. It was gone for an instant at each change, and the game, which
  looks at it every second, could then find nothing (`COROQ_FILE_SWAP=0`: as before).
- **Launcher:** The DualSense's triggers, the buttons of the pad and Sharpening say the same help as in the game's menu.
  The buttons said nothing.
- **Launcher:** Values are written as in the game's menu: decimals in Chinese, On and Off for HDR, nits for Highlights,
  whole degrees for Frame Warp. Render scale goes from low to high.
- **Launcher:** Put back, the camera of one kind of vehicle follows Vehicle camera again, as in F10, instead of going to
  Auto.
- **Launcher:** The help of Preset no longer says that it applies at once: some of its settings wait for the next
  launch.
- **Launcher:** The game's Overview follows what is changed in F10, in F9 or with `coroq-cli` during the play: preset,
  sizes, frame generation, ray tracing. It kept what it said until the page was opened again.
- **Launcher:** A language chosen in F10 while the launcher was closed is taken at its next start. It put its own back
  in the game.
- **Launcher:** The help of Resolution names the row and the choice that follow your screen's shape. It named one that
  no longer exists.
- **Launcher:** When the game's Overview warns of a picture too heavy for the card, its button opens the setting to
  lower: Upscaling, its mode, Ray tracing or Texture detail. It opened the page and left you to look for it.
- **Launcher:** Options of the game that Coroq holds at a lower level say so, as in F10: Ray-traced sun shadows,
  Ray-traced local shadows, Light through thin surfaces, Tree tessellation. A higher level could be picked and did
  nothing, without a word.
- **Launcher:** Aspect ratio gives the size the game draws and the size shown, as Resolution does.
- **Launcher:** Put back, Sharpening forgets its filter too, as in F10. The preset went on counting it as changed.
- **Launcher:** Before a first game, AMD Anti-Lag 2 and Intel XeLL say that they apply at the next launch, as in F10.
  They said at once, though a game started without them cannot take them.
- **Launcher:** On an RTX 40 with MFG Unlocker on, ×5 can be chosen too. The list went from ×4 to ×6.
- **In-game menu:** The presets counted a card's memory in exact gigabytes, but a card sold with 8, 10 or 12 GB reports
  a little less. On a card of 10 GB, the Quality preset was not the launcher's, so one of the two said that a setting
  had been changed; without the launcher's own choices, the textures were those of the size below. F10 now rounds as the
  launcher does.
- **In-game menu (Series S):** With no resolution chosen, the sizes and the upscaling mode suggested before the world is
  drawn start from the console's own 1080p, no longer from 4K.
- **In-game menu:** The F9 panel and the keys no longer go back to their defaults for a second when the settings file is
  away at the very moment the game looks at it, as while another program replaces it (`COROQ_SETTINGS_RETRY=0`).
- **In-game menu:** With no upscaler chosen, F10 names the one the game takes on this card: DLSS on an RTX, XeSS on an
  Arc, FSR on the others. It said Default and left out the settings of the one at work.
- **In-game menu:** Display mode says when its choice cannot be written in the settings file. The mode changed, then
  went back at the next launch without a word.
- **In-game menu:** A panel position written in capitals in `overlay.toml` is read, as in the launcher.
- **In-game menu:** A click on the choice already in force changes nothing, as in the launcher. It dropped the Undo of
  the preset just picked.
- **In-game menu:** Put back to its default on an Intel card, Ray tracing goes to Off, as in the launcher and at a first
  start. F10 turned it on for the next launch.
- **In-game menu:** Shadow quality and Ray tracing quality say Default, as in the launcher, until the game has told its
  own values. They said Mixed.
- **In-game menu:** Before a first game with frame generation, F10 said that DLSS stops at ×4 on RTX 50 cards, and at ×2
  on RTX 40 cards even with MFG Unlocker on, which is the default. It now says that ×5 and above are checked at the next
  game on an RTX 50, and offers up to ×6 on such an RTX 40, as the launcher does.
- **Engine and performance:** With eight recording threads, the layer no longer puts "off" in the game's own setting for
  asynchronous compute, which the game then wrote to its settings file. The game never reads it back from there, so
  nothing changes in play; the row in F10 still says "off" while that queue is not in use.
- **Engine and performance:** With the game's own five recording threads (`COROQ_SUBRENDER_WORKERS=5`), Asynchronous
  compute set to "off" now turns that queue off, from the next start. It changed a value the game never reads.
- **Engine and performance:** On a laptop with two graphics chips, the engine could take the screen for one of the card
  that runs the game: Direct3D lists the screens on the card Windows picked for the program, not on the one they are
  wired to. The pictures then came from a queue of the engine's own, which such laptops can refuse at the first one, and
  DLSS frame generation could be restarted on a count that only holds when that card drives the screen. The engine now
  asks Windows how the screens are wired, and the log says when the two answers differ (`COROQ_DISPLAY_PATHS=0`:
  Direct3D's list alone, as before).
- **Engine and performance:** Four counts per frame that the log gives every five seconds were about five times too
  high: command allocators, objects made, copies of small buffers and buffer views looked at. What five seconds had
  counted was divided by the frames of the last second.
- **Engine and performance:** With ray tracing off, the pool of the small copies kept in the PC's memory never used a
  place twice. Once full, it held 112 to 128 MB for 8 to 18 MB in use, and Windows made 30 to 100 buffers a second in
  its stead, on the game's own threads. A place is now used again as soon as the card is done with it, and the pool
  holds little more than what is in use (`COROQ_PC_COPY_REUSE=0`).
- **Engine and performance:** A small copy kept in the PC's memory starts on zeros even in memory used for the first
  time. Direct3D gives clean memory almost always, not always.
- **Engine and performance:** When a compute shader is missing, because the PC is short of memory or the graphics card
  refused it, its call is left out, and the numbers it should have written keep older bytes. A later call could take its
  size from them, up to four billion groups, and hang the graphics card. While a compute shader is waited for, held back
  or refused, and for 60 frames after the last call left out, the card now checks those numbers first: a senseless one
  runs nothing, the others stay as they are, and the log says how many ran empty, with their shader and the phase. When
  no shader is missing, nothing changes (`COROQ_INDIRECT_MISSING_GUARD=0`: as before).
- **Engine and performance:** The log says when `graphics.json` is held or refused as the game starts. The file is read
  before the log opens, and that line was lost.
- **Picture:** FSR gets the picture and the motion vectors in copies of exactly the size the game renders at. A copy
  kept from a larger size could be handed over again, and FSR 4.1.2 draws a corrupted picture from an input even a few
  pixels too large (`COROQ_FSR_EXACT_INPUTS=0`: as before).
- **Picture (Series S):** With upscaling off, as in the Console preset, the edges are smooth again. A real Series S
  rebuilds its picture with AMD's FidelityFX upscaler. On a PC, nothing did that work with upscaling off: the picture
  was only stretched from two thirds of its size, with stair-stepped edges. FSR now does it on every card, from the size
  the console draws at, or from the game's render scale when one is chosen; DLSS or XeSS does it if FSR's files are
  missing. When the chosen upscaler is not there for the card, FSR takes its place in the chosen mode. F10 and the
  launcher say so. Series X does not change (`COROQ_S_FALLBACK=nis`: the stretched picture, as before).
- **Picture (Series S):** Full-resolution reflections can be chosen on Series S too, in F10 and in the launcher, with
  ray tracing on. Only Series X had them, though the game traces its reflections the same way on both, at half the
  render size. They stay off by default (`COROQ_RT_SPECULAR_FULL=1`: on).
- **Picture:** With ray tracing off, the light the game measures at a few places is no longer close to zero indoors. The
  brightness of the phone's screen is one of the things it sets. That light is now at least three times the even light
  that stands in for the rays, which follows the hour (`COROQ_RT_ABSENT_LIGHT_RECORDS=0`: as before).
- **Picture:** Tattoos, badges and other marks on a character's skin and clothes are drawn once and kept. On a PC short
  of memory, one whose shader was not made yet could be skipped, and the mark stayed missing or the skin black. The
  engine waited for only six of the 339 programs that draw them; it now knows all of them by their name, on both
  consoles (`COROQ_DECORATION_WAIT=0`: the six, as before).
- **Picture:** With the lighting phase split over several threads (`COROQ_LIGHTING_SPLIT=1`, off by default), a part
  could draw with the draw mode, the light constants and the constants that follow the clock its thread had kept from
  another phase, the scene of the mirrors among them. Each part now starts with those of the whole phase
  (`COROQ_LIGHTING_PART_CONSTANTS=0`).
- **Picture:** With the lighting phase split in four (`COROQ_LIGHTING_SPLIT_4WAY`, off by default), the first part could
  be handed to the graphics card before the second had written the buffers both read. It now ends after them
  (`COROQ_LIGHTING_A1_AFTER_WRITES=0`). The part times of `COROQ_LIGHTING_PROF=1` say how long each part waited.
- **Picture:** With the lighting phase split in three or four (off by default), two shared tables that only this phase
  fills could be filled by another part than in the whole phase, from that part's own views. The parts now fill them in
  the game's order (`COROQ_LIGHTING_BLOCKS_IN_ORDER=0`).
- **Picture:** With the lighting phase or phase 11 split over several threads (off by default), each part started with
  nothing bound, so a pass that counts on a view or on constants an earlier part had left could draw without them. A
  part now reads what the one before it left, and waits for it only when it changes what is read. The phase stays whole
  for a while when that cannot be had in time, and as long as the game's asynchronous compute runs
  (`COROQ_SPLIT_LEFT_BOUND=0`).
- **Memory and streaming:** On a PC with more than 16 GB and much of it free, the game drew 12 to 15 % fewer objects on
  the fast road at night. Since 1.3.0, the streaming memory kept ready for the next request could grow to 2 GB. Once it
  was that large, none of it went back to Windows any more, and the game's reads queued up to their limit. It stays
  within 512 MB again (`COROQ_PAGER_WARM_MB=2048`: as in 1.3).
- **Memory and streaming:** An integrated graphics chip was read as a card of the few hundred megabytes set aside for
  it, although it also uses the PC's memory. Once its memory stayed over Windows' budget, the game's textures were cut
  to 210 MB on a Radeon 780M and to 64 MB on an Arc 140V. The engine now counts what the chip shares with the PC, as
  Windows does (`COROQ_CARD_SHARED_MEMORY=0`: the chip's own part alone).
- **Memory and streaming:** With ray tracing off or missing, the programs of the indirect light that need it are left
  out, and nothing writes their buffers. Where the render targets share memory, those buffers now have memory of their
  own: what reads them finds zeros, not the bytes of another picture (`COROQ_ALIAS_UNWRITTEN=0`: shared as the others).
- **Upscaling and frame generation:** Pause in game menus works on every card. Only the unofficial DLSS frame generation
  of RTX 20 and 30 cards stopped while a menu of the game was open; DLSS on RTX 40 and 50, FSR and XeSS went on and made
  frames of the menu, though the option was shown for them too (`COROQ_MENU_FG_PAUSE=0`: they go on).
- **Upscaling and frame generation:** When the size of the picture changed with DLSS 5 on, its model for the new size
  was loaded while the card could still hold the one before: the memory of both for up to half a second, where a card of
  8 GB has room for one at best. The one before is now given back first.
- **Upscaling and frame generation:** With the log limited to warnings (`COROQ_LOG=warn`), Ray Reconstruction was said
  to be missing on every card: NVIDIA's answer was kept only when its line went to the log.
- **Upscaling and frame generation:** The first time DLSS ran on an RTX 50 card, the game stood still for about 14
  seconds at the entry into the world. NVIDIA's driver compiles Super Resolution, then Ray Reconstruction, the first
  time each is made, and keeps them for the next starts; they were made at the first picture that needed them. They are
  now made during the loading, on a thread of their own. If the world comes first, the loading picture stays up until
  they are ready, and no picture waits for NVIDIA's runtime for more than half a second (`COROQ_DLSS_AHEAD=0`: made at
  the first picture that needs them).
- **Ray tracing:** The game can trace its indirect light and its reflections in several forms, with the rays sorted
  first or not. Only the form Series X uses was known; Series S was seen preparing its rays for the other one. At large
  render sizes the last rays of a form that was not known could be lost, since a card takes no more than 65,535 groups
  at once. All of them now run in parts (`COROQ_INDIRECT_SPLIT_RAY_FORMS=0`: as before). With ray tracing off, all of
  them are left out, no longer that form alone (`COROQ_RT_ABSENT_WALKS=run`: none).
- **Ray tracing:** The game keeps the structures its rays run through in a room of 250 MB on Series S, and on Series X
  when their quality is Low, against 500 MB elsewhere. When the room is full, it leaves structures out, others at each
  frame, and far buildings can blink in reflections. It now has 500 MB everywhere. Only what is used takes card memory
  (`COROQ_RT_STRUCTURE_ROOM=0`: the game's own room, as before).
- **Ray tracing:** Where the engine cuts a long list of the game into parts, as it does on Intel Arc B cards, rays asked
  for in one part could see the moving objects where they were one picture before, although they had been placed anew
  earlier in the same list. The parts now count as one list, on every card (`COROQ_RT_LIST_PARTS=0`: as before).
- **AMD:** With ray tracing, a shape whose numbers are still loading is built as a single point instead of as corners
  that are not numbers. Those switch its triangles off, and the update that follows, with the numbers there, would
  switch them on again, which Direct3D 12 does not allow: Radeon RX 6000 cards have been lost there. The shape is
  invisible either way (`COROQ_RT_BROKEN_POINTS=0`: the numbers as they are; `1`: on any card).
- **AMD:** On Radeon RX 7000 cards, the pieces of plants that a car throws up in the crop fields are drawn one draw
  after the other. Drawn side by side, they have hung an RX 7900 XT. They stay in the picture, and no other draw waits
  (`COROQ_MESH_ORDER=0`: side by side; `1`: one after the other on any card).
- **AMD:** The engine picks its precautions with AMD's driver by the generation of the chip, which it knows by its
  number. The Radeon 840M and 860M, the chip of the second Steam Deck and those of the Ryzen 9000 were missing from the
  list, and ran without them. They now take those of their generation; each keeps its own switch.
- **Intel:** Fewer shaders are compiled at once, in Shader Preparation and while playing: 3 on a PC with 16 GB of
  memory, 4 with 24 GB, 6 above, in a single process. Intel's driver can take 2 GB for one shader, and an Arc B580 has
  hung with six at once on a PC of 16 GB. Before, that PC ran up to 8, and a large one up to 32. The preparation takes
  longer (`COROQ_COMPILER_WORKERS_INTEL=0`: as on other cards; a number: that many at most).
- **Intel:** With ray tracing, a shape the game updates as it moves is built for build speed, no longer for tracing
  speed, and an update starts only from a structure of its own command list or of one already sent to the card;
  otherwise the shape is built again. An Arc B580 has hung in such an update (`COROQ_ARC_RT_UPDATES=0`: as before;
  `fast` or `sent`: one of the two rules).
- **Intel:** Turning Xe Low Latency on or off waits until the card has finished the frames it was sent, a few hundredths
  of a second, as Intel asks of a game. It was changed in the middle of them (`COROQ_XELL_MODE_WAIT=0`: as before).
- **Intel:** On Arc B cards and the Arc 140V, the engine cuts the game's long lists into short ones, several hundred for
  a frame, and each of them counted towards the 256 it sends ahead of the card. The game stood still in the middle of a
  full frame until the card had drawn part of it. These cards now have room for 1,024 (`COROQ_ARC_LISTS_AHEAD=0`: 256,
  as before).
- **Shaders:** On a PC with 24 GB of memory or less, "Maximum" and the preparation you wait for before playing now use
  every thread of the processor, as the launcher says. They stopped at 8 threads up to 16 GB and at 12 above: fewer than
  "Normal" on many laptops. A preparation already running when you press Play gets every thread too. The free memory
  still decides how many work at once (`COROQ_PRECOMPILE_ALL_CORES=0`: as before).
- **Diagnostics:** With ray tracing off, the log gave errors in the first second of the city, about memory of the game
  read where only the graphics card holds it. The picture never depended on it: some came from the check that a page can
  be read, the others from the copies made for programs that read memory by address. Neither is an error any more.
- **Diagnostics:** The line on the graphics card, at the start of the log, said that the alias pool shares its memory on
  any card under 12 GB, even where the pool does not, as on a Radeon RX 5700 XT, which traces no rays. The line now asks
  the pool.

## [1.3.2] - 2026-12-23

Your settings, kept and applied: the cases found where a choice made in the launcher or in F10 was lost, ignored or
shown differently in the other one.

### Changed

- **Upscaling and frame generation:** DLSS, FSR and XeSS render at Quality when no mode was picked, or after Default in
  F10, as both menus show. They rendered at Performance: without a choice of yours, the picture is now sharper and the
  frame rate lower than in 1.3.1, and Performance brings it back (`COROQ_UPSCALER_DEFAULT=0`).
- **In-game menu:** With Series S as the console, the aspect ratio can be changed in the game, as in the launcher:
  Screen, 21:9 and 32:9 were grayed out there, though Series S draws them like Series X.
- **In-game menu:** Upscaling mode opens as a list, with the mouse, the keyboard or a controller. The size each mode
  renders stands beside its name, and a mode the screen is too large for is grayed out, with the reason
  (`COROQ_F10_LISTS=0`: arrows, as before).
- **In-game menu:** The other rows of more than four names open as a list too: the DLSS model, the RT denoiser tuning,
  the processor cores and the place of the benchmark panel.
- **In-game menu:** In the left column, the mark slides from page to page as in the launcher, and the page fades in
  quickly. What the pointer is over lights up, and gives a little when pressed. Nothing moves when Windows' animation
  effects are off (`COROQ_F10_SLIDE=0`: the mark jumps, as before).
- **Launcher:** `coroq-cli` takes the quality mode and the sharpening while XeSS upscales, as with DLSS and FSR.
- **Launcher:** The icons of Coroq's programs, of its shortcuts and of its installer show the logo alone, on a
  transparent ground. The copper square behind it is gone. At the first start after an update, Windows is asked to draw
  them again instead of keeping the former ones.
- **Launcher:** The rounded corner where a page meets the side bar and the title bar is back, sharp at every display
  scale, in a window and maximized.
- **Launcher:** The About page opens with a banner, then gives the version, the licenses and the community one row
  each. The list of components opens in its row, and each license text has its button.
- **Launcher:** What's new opens with the state of the update. Below it, what this version brings stands beside its
  known issues and the other versions, and all the notes of a version open in place.
- **Launcher:** The movements are shorter. A page, a tab, a list, a menu or a window moves as soon as it is drawn,
  without letting the page before leave first, and the movement is over within a fifth of a second instead of up to six
  tenths. A click during a movement goes on from where it is, and nothing moves when Windows' animations are off
  (`COROQ_LAUNCHER_PACE=0`: the former pace).
- **Launcher:** The window and the pages opened for the first time come up sooner. The code they need is noted in the
  `early` folder, beside the settings, and made ready at the next start while the window opens
  (`COROQ_LAUNCHER_EARLY=0`).
- **Launcher:** Changing page takes less work: what did not change is neither read nor measured again.
- **Launcher:** Upscaling mode is a list, in Quick settings, in Graphics and in the search: every mode at once, in the
  order of F10, with the size it renders beside its name, and the reason under one that your resolution does not allow.
  DLSS model, Ray Reconstruction model, ray tracing denoiser, processor cores and the place of the benchmark panel open
  as lists too (`COROQ_LAUNCHER_LISTS=0`: the arrows).
- **Setup:** The installer is called `CoroqSetup.exe` in every release, without the version.
- **Engine and performance:** The log says that film grain and lens flares changed in the launcher apply at once, as
  they do. It said "at the next start".
- **Engine and performance:** The log names a language, a console or a sound device it cannot read in the settings file,
  as it does for every other setting, and no longer counts a value left `null` as a mistake.

### Fixed

- **Launcher and in-game menu:** A settings file that Windows refuses to the game no longer costs all the settings. One
  refusal at the start, by an antivirus for instance, was enough for the game to play with the defaults and to put the
  choices made in F10 where no game read them again. The game now waits for a file held a moment, and reads one it may
  not write. What is chosen in F10 is kept apart, and the launcher puts it back in the file of that game after the play.
  F10 and the launcher both say which file is refused (`COROQ_SETTINGS_CARRIED=0`).
- **Launcher:** A settings file held by another program, or damaged, no longer passes for a new one: your settings were
  replaced by the defaults at the next change. The page says what is wrong and waits; a damaged file is kept beside the
  new one.
- **In-game menu:** Closing the game with F10 open keeps the choices that waited for Apply, for the next start. They
  were lost with Alt+F4, the window's cross or a stop from the launcher (`COROQ_F10_KEEP_AT_END=0`).
- **Game (saves):** Closing the game with its own Settings page still open keeps what was changed on it, the brightness
  included. The game writes these choices only once the page is left, so Alt+F4, the window's cross, Quit in F10 or a
  stop from the launcher lost them. The page is now left first, as you would with B, and the exit waits for the save:
  a quarter of a second as a rule, under a second at most. With that page closed, nothing waits
  (`COROQ_EXIT_LEAVES_MENU=0`).
- **In-game menu:** F10 looks the same whether the F9 panel is on the screen or not. The panel was drawn under the menu:
  its figures showed through it and moved twice a second, and the menu cut it in two. It now stays beside F10 where it
  fits whole, gives way until F10 is closed where it does not, and is shown in small on the Overlay page while you set
  it (`COROQ_PANEL_BESIDE_MENU=0`: as before).
- **In-game menu:** The frame rate at the bottom left of F10 stays there while the F9 panel is on the screen.
- **In-game menu:** An option of the F9 panel, of the keys or of the controller changed in F10 no longer sends the panel
  from its advanced view back to the simple one.
- **Launcher and in-game menu:** Resolution offers the same sizes in both, your screen's own sizes and wide shapes
  included. F10 no longer locks the row after a size was chosen in the launcher, and a size put back in one is put back
  in the other.
- **Launcher and in-game menu:** Going from the Balanced preset to Quality or Performance no longer turns NVIDIA Reflex
  off, nor does a preset of your own that does not mention it. The reset button of Upscaling brings the automatic choice
  back instead of turning the upscaler off.
- **In-game menu:** Choices that wait for Apply are judged together. With FSR in force, DLSS and ×4 chosen in one go
  gave DLSS alone, and nothing said so. A choice that cannot be taken is now named, with the reason.
- **Launcher and in-game menu:** Aspect ratio shows the same choice in both when none was made: Screen, or 16:9 in a
  window. The launcher said 16:9 while the game filled a wide screen, and its reset button wrote it. Picture fit is
  always shown under it, as in F10.
- **Launcher:** A setting put back in F10 no longer counts as a change of the preset in the launcher.
- **In-game menu:** The background of the F9 panel shows its default, 88%, and can be put back to it.
- **Launcher:** The shaders a game leaves to prepare are now prepared once it is closed. The launcher took them for
  those that wait for the game's world, so the small preparation window opened at the next launch for them. Its numbers
  no longer count twice those that wait (`COROQ_PRECOMPILE_WAITING_APART=0`: as before).
- **Launcher:** A shared preset that sets Ray Reconstruction opens again.
- **In-game menu:** A settings file where the display or the sound is written `null` takes the choices of these pages
  again.
- **Launcher:** A key, the native keyboard or a vehicle's keys changed in the launcher at the very moment the game saves
  one of its own settings no longer undoes the game's change. These three were the only ones not to wait their turn.
- **In-game menu:** A restart asked from the left column that cannot happen, because the settings are not written, says
  why.
- **In-game menu:** Wide interface no longer shows on a 16:9 screen, where it does nothing.
- **Engine and performance:** What a shader reads through a null address is zeros on every PC. Coroq relied on Windows
  for it, which gives clean memory almost always, not always.
- **Launcher:** With a controller, the stick and the directional pad move in an open list, and B closes it. The list
  stayed on its choice, and B went back to the library.

## [1.3.1] - 2026-12-22

DLSS 5 ready before play, and only where it fits; less work for the processor in dense streets; textures and sound that
come back by themselves; a city that no longer stalls on a card with little memory; smaller updates; and several causes
of crashes corrected.

### Added

- **In-game menu:** A line under Sound › Output device says which output plays when it is not the chosen one, or that
  the game has no sound. The help beside it says why.
- **Engine and performance:** The log says when the game waited more than 100 ms for a free frame batch: how long, and
  how many batches were out, one line every ten seconds at most. The wait itself, 5 seconds at most, was already in
  1.3.0 (`COROQ_FRAME_BATCH_WAIT=0`: no wait, and no line).
- **Engine and performance:** The log says once when a save folder holds the index of another save, which the game does
  not see.
- **Picture:** Texture sharpness, under the anisotropic filtering in F10 and in the launcher. Sharp, the default, gives
  the detail the game asks for; Soft gives one level less, which shimmers less on fine patterns; Off drops it. It applies
  while playing, and `COROQ_SECOND_LOD_BIAS` still has the last word.
- **Picture:** Full-resolution reflections, off by default, under Advanced ray tracing in F10 and in the launcher.
  The game traces reflections at half the render size; this traces them at the full size. They are sharper, for four times
  the work, so the frame rate drops. It applies at the next start, on Series X with ray tracing on
  (`COROQ_RT_SPECULAR_FULL=1`). At render sizes above 1080p their work is done in parts, since a card takes no more than
  65,535 groups at once (`COROQ_INDIRECT_SPLIT_UHD=0`). The Performance preset turns it off.
- **Launcher:** After a stop in the NVIDIA driver with frame generation off, the window says what helps: update the
  driver, then, if it happens again, Developer Mode in Windows, which lets the engine hold back the driver's background
  compilation during play. A button opens Windows' page; Coroq never turns the mode on. The crash report now gives the
  state of frame generation and of that work, and the guides say what the mode can cost.
- **Game (controls):** Key files take `MB4`, `MB5` and `Bksp` for `Mouse4`, `Mouse5` and `Backspace`. The engine and the
  launcher still write the full names.

### Changed

- **Launcher:** An update downloads only the files that changed. Beside its whole archive, a release may offer a small one
  for each of the last versions; from 1.2.9 to 1.3.0, it would have been 26 MB instead of 445. The launcher takes it when
  `SHA256SUMS.txt` names it for the installed version and every file it leaves out is intact on this PC, and the whole
  archive in any other case (`COROQ_SMALL_UPDATES=0`). A server that is busy or silent is asked again at the next check
  before the whole archive is taken. Launchers up to 1.3.0 always take the whole archive, so the first update to gain
  from it is the one that follows this version.
- **Launcher:** In French, one word for one thing: a setting is a "paramètre", as in Windows and in the game, and a
  time spent in a game a "partie", in the launcher, F10, Setup, the command line and the guides. "Réglage" and
  "session" stood beside them, sometimes on the same page. The other languages got the same for a few words, such as
  Delete, Replace or Try again.
- **Launcher:** Units, percentages, dates and keys are written in each language's own way (мс and ГГц in Russian, Strg
  in German), and a line no longer ends between a figure and its unit.
- **Launcher:** Shorter pages: a state, a size or a name is said once in each place.
- **Launcher and in-game menu:** What the frame rate limit counts, the displayed frames or the rendered ones, is chosen
  right under the limit again, in the quick settings too. The row stays there wherever frames can be generated, so that
  no other row moves when the limit or frame generation changes. In 1.3.0, it stood in Graphics only, and showed with
  frame generation on. Its two choices now stand side by side.
- **Launcher:** Pages, the tabs of a game, the views of Performance, the pages of the settings and the steps of Setup pass
  into one another in about a quarter of a second: the one that leaves fades, the next comes from the side where it
  stands in the list, and the mark of the entry, the tab or the choice slides to its new place. On a game's page, the
  picture, the cover, the title and the Play button take their new size with the header. Nothing moves when Windows'
  animation effects are off.
- **Upscaling and frame generation:** DLSS 5 loads its model on a thread of its own: the pictures go on meanwhile, and
  it takes over once it is whole (`COROQ_DLSS_NR_THREAD=0`). Where memory is calm, that is done in the loading or the
  menu before the world (`COROQ_DLSS_NR_AHEAD=0`). Before, the picture stood still for 0.1 to 0.3 s each time. With
  DLSS as the upscaler, or with DLSS frame generation, a size chosen while playing still holds it: NVIDIA's runtime
  takes one call at a time.
- **Upscaling and frame generation:** In Auto, DLSS 5 has its other sizes ready, loaded in a loading or a menu when
  there is room for them, so that going from one to another is a swap. They are the first to go when memory gets short.
  Another format of picture, or HDR turned on or off, no longer loads the model again.
- **Memory and streaming:** A block of streamed textures left empty is held for the next one, for 10 seconds at most,
  instead of being destroyed and made again on the game's own threads, 20 to 110 ms each time on a full card. It goes
  back at once when the card is short (`COROQ_TEXTURE_HEAP_KEPT=0`).
- **Memory and streaming:** On a full card, the textures in use go ahead of those kept in case they come back: when one
  finds no room, the kept ones of its size make way for the next, the oldest first. They stayed for 10 seconds while
  textures in use went to the PC's memory, which the card reads more slowly. Nothing changes on a card with room
  (`COROQ_MIP_LIVE_FIRST=0`).
- **Memory and streaming:** A block of the PC's memory made while the game waits for it is small: 8 MB for the geometry
  that finds no room on a card of 10 GB or less (16 MB on a larger one), 32 MB for uploads when the PC is short of
  memory. They were of 128 MB, and each held the game for 57 to 94 ms on a simulated card of 8 GB: the two hitches of
  more than 100 ms of the fast road came from there (`COROQ_PC_DEMAND_HEAPS_SMALL=0`).
- **Memory and streaming:** PCs with more than 24 GB of memory: when Windows is nearly out of memory, the textures kept
  in case they come back go first, and the game's share of the video memory is lowered only if that was not enough
  after 3 seconds, or at once under 512 MB. Both were done together, which paused DLSS 5 (`COROQ_MARGIN_KEPT_FIRST=0`).
- **Engine and performance:** The pass that makes the buffers of the title's heap ready, once a frame, no longer looks each
  of its 6,000 copies up in a table of those already asked for, which never held one.
- **Game (audio):** An output that refuses the game's sound is asked again by itself after 5, 15 and 60 seconds, then
  every minute, and as soon as Windows tells of a change. The game goes back to it once it accepts, and the sound that
  plays is not cut before (`COROQ_AUDIO_RETURN=0`: only when a device changes, unless no output takes the sound).
- **Engine and performance:** The names of the pipelines a command list binds are put in order when a report reads them, no
  longer at each first bind (`COROQ_NAMES_SORTED_LATE=0`).
- **Engine and performance:** When a view of the title's heap changes, the same pass touches only what differs in it
  (`COROQ_HEAP_BOUNDS_KEPT=0`), and a command list holds the copies it made ready as one, no longer one by one
  (`COROQ_HEAP_HOLD_WHOLE=0`).
- **Engine and performance:** The groups of textures and buffers a shader reads from the game's tables are copied at once
  from the descriptors every command list shares, where each list found, checked and described them again
  (`COROQ_BUNDLE_FROM_STAGED=0`).
- **Engine and performance:** A command list asks once whether a streamed texture its shaders read is ready, no longer
  at every draw: some 38,000 times per frame downtown, for about 130 textures (`COROQ_STREAMED_READY=0`). This change
  and the three above it took the same flight downtown from 44 to 48 frames per second where the processor sets the
  pace: DLSS Performance to 1280x720, ray tracing off, on a Ryzen 9 9950X3D. Where the card does, nothing changes.
- **Engine and performance:** The thread that reports the driver's own compiles lists the PC's threads once a minute, for
  its line of the log, no longer every two seconds. On a PC with 15,000 threads open, each list took about 115 ms of
  processor time.

### Removed

- **Picture:** The row Texture level bias, which changed nothing in the game. A settings file or a preset that still holds
  it is read without a warning.
- **Launcher and in-game menu:** What 1.3.0 took away or moved without saying so. The launcher no longer gives, under
  each setting, the value recommended for this PC with its Apply, nor how many settings differ from it, and the Optimize
  window is gone. Balanced sets these values together, but for the console, the resolution, the frame rate limit and the
  streaming memory, and `coroq-cli recommend` lists them all with the reason for each. Restore previous settings, kept
  on the disk until used, became Undo, which lasts until the next change or until the launcher closes. A preset saved by
  the player holds the resolution, the frame rate limit, the latency option and the picture settings of Graphics; no
  longer the rest of Display (camera, screen effects, HDR, gamma, display mode), nor the frame pacing and memory rows.
  One saved before 1.3.0 applies whole until it is saved again. F9 no longer says in words what limits the frame rate:
  the figure of the CPU or of the GPU turns orange, or the limit reached is given, and the words are in F10, Overlay ›
  Benchmark and measuring. The video memory budget is in the help of VRAM limit, in F10, Graphics › Memory, and what
  sets it is said only once that memory is full. The advanced view of F9 no longer has the average rate, the shortest
  and the median frame time, the time measured, the 30 and 60 FPS targets, the commit charge, the shared memory, the
  working set, the textures on the card and in the PC's memory, the uses of video memory after the three largest, the
  cores and threads, the engine's share of the processor, the time to submit, the wait for the card, the pipelines, or
  what the next press of its key does.

### Fixed

- **Launcher:** The game could fail to start, a few seconds after Play, when shaders were left to prepare and
  Load the shaders at game start was on: the small window shown meanwhile asked for a text that 1.3.0 had dropped,
  and the launch stopped there. The text is back, a missing one leaves a blank, and a failure in that window no
  longer stops the game (`warmHint`).
- **Launcher:** The log hid the line that names the source file when a program of Coroq stops on an error of its
  own. It now keeps the file's name and the line, without the folders.
- **In-game menu:** In Chinese, the name of an output could show a “?” for a letter, as in the word for a headset
  (头戴式耳机): the menu only held the letters of its own texts. It holds those of the usual names of outputs too.
- **Launcher:** In a small window or at a large display scale, the list of the game's settings keeps more room, lists
  and help fade at their ends instead of cutting a line, and the words of keys and choices are whole.
- **Launcher:** On a very small window, such as on a 1280x800 screen at 150%, the name of a setting could be cut in the
  middle of a word, the line under the title of a game ended with dots, and the search of the library went past the edge.
  The choice now goes below the name, that line takes a second one, and the search field a row of its own.
- **Languages:** In Russian, F10 cut the name of the setting that unlocks multiple frame generation.
- **Launcher:** A language chosen in F10, or a new Windows theme, while the game runs: the window is drawn again once
  nothing is open in it.
- **Launcher:** A slider of a game's settings, moved less than half a second before another game was opened, was written
  in the settings of that other game. It is now written before anything else opens.
- **Launcher:** An outline appeared around the entry, the tab or the choice that had been clicked. It is there for the
  keyboard and the controller only, as in Windows. In the side bar, the list also cut its top: it is now drawn inside the
  entry.
- **Launcher:** The log's window names the game in full: its buttons go below when they do not fit beside the name.
- **Launcher:** A preparation of the Complete level that stopped, or was paused, before its shaders were counted read
  "Stopped at 100%" or "Paused at 100%": the figure was that of the Essential level, already made. No figure is given
  until there is one.
- **Launcher:** A tooltip repeated the name of a game, a run or a shot that could be read whole under it. It is given
  only where the name is cut.
- **In-game menu:** With DLSS chosen in a run that had started without an upscaler, the row DLSS model was closed as if
  DLSS could not be used. It is open: the choice is for the next start, like DLSS itself.
- **Launcher and in-game menu:** The search finds the VRAM limit, the draw distance, the crowd and traffic densities and
  the sharpness by the words meant for them, such as "video memory" or "pedestrians".
- **Launcher and in-game menu:** The frame generator and the automatic generation can be chosen before frame generation
  is turned on, as in 1.2.9. 1.3.0 showed them only while it was on, so XeSS, which starts with the next launch, could
  not be made ready. With frame generation off, the generator shown is the one that would run on this PC.
- **Launcher and in-game menu:** The internal resolution could not go past 77% with the arrows: there the mode became
  Ultra Quality, and the row went away from under the cursor. It now stays, with Ultra Quality too.
- **In-game menu:** Where nothing can generate frames, the row of frame generation is there again, locked, and says why.
  1.3.0 took it away.
- **Launcher and in-game menu:** DLSS Ray Reconstruction and AMD FSR Ray Regeneration are there again with ray tracing
  off, locked, and say that they need it. 1.3.0 hid them. One that was left on can still be turned off.
- **In-game menu:** On an RTX card, the help of the upscaler, of frame generation and of its generator says why DLSS is
  not offered, such as an old driver or Windows' GPU scheduling turned off. 1.3.0 took DLSS out of the choices without a
  word.
- **In-game menu:** The guides gave the game's own 30 FPS as the default of the frame rate limit. It is Unlocked, which
  is also what Delete or Y puts back.
- **Launcher:** In high contrast, the notices, the button of the compare bar and the lines of the trend stand out from
  what is around them.
- **Engine and performance:** The game ended when it looked for the ground under a character in a list of contacts that
  was gone while its count was not. The answer is now no ground, as with no contact; `COROQ_ENTITY_FAULT=1` ends the run
  as before, here and in the reads that 1.3.0 answered.
- **Engine and performance:** The game ended its own run when it emptied its navigation data, on a change of content,
  while one object of it was still loading or in use. The object stays in memory and the others go
  (`COROQ_REGISTRY_RELEASE=0`, which also turns off the correction below and the one of 1.3.0 for unloads).
- **Engine and performance:** Content loaded again after an unload that had met an object still in use lacked the files
  which that unload had removed. What stayed open is unloaded again, at once and before the next load, and the title
  then opens the content with all its files. If an object is still in use even then, those files stay missing, and the
  log says so (`COROQ_CONTENT_RELOAD=0`).
- **Engine and performance:** A crash that had damaged the stack of its thread left only the few lines of the stop
  watcher, with the code Windows gave: the backtrace faulted in its turn, until Windows ended the game. The full report
  is now written as the fault happens. Its backtrace stops where the stack can no longer be trusted and says why, the
  return addresses still found there follow as a guess, and a jump to data is called one. The stop watcher adds its code
  to that report, where it wrote a second one.
- **Engine and performance:** With the lighting phase split over several threads (`COROQ_LIGHTING_SPLIT=1`, off by
  default), the glass of buildings could flicker at night. The part that lights the reflections now always waits for the
  part that sets the views they share, as in the game's own order.
- **Picture:** With DLSS Ray Reconstruction, off by default, the reflections on water could shimmer at night: the
  denoiser was given what lies under the water. It is now given the water's own surface, the one the game traces its
  reflections from (`COROQ_RR_WATER=0`).
- **Picture:** With DLSS Ray Reconstruction, some frames went without the distance of what the reflections show: the
  title records its lists in parallel, and the upscaler's is sometimes recorded before the one of the reflections. The
  distance is written by the card before it is read, so it is now given in those frames too (`COROQ_RR_HIT_AHEAD=0`).
- **Picture:** With DLSS Ray Reconstruction and reflections traced at the full render size, as with global illumination on
  Ultra, no frame had that distance: the title resolves them in other programs then, which are now read as well.
- **Memory and streaming:** Cards of 10 GB or less: once Windows was close to its memory limit, or with under 2 GB of
  RAM free, the geometry that found no room on the card was put there all the same, past its budget, and the city could
  fall to 1 or 2 FPS on a simulated card of 8 GB. It goes to the PC's memory: a block on the card takes as much of that
  limit, and once the card is full only the last 512 MB of RAM are kept (`COROQ_PC_TILES_SHORT_MARGIN=0`).
- **Memory and streaming:** Emptying a sparse texture heap now only uses room other heaps already have. Without any, the
  texture was made in the PC's memory and thrown away at once, or a new heap was made to empty the old one.
- **Memory and streaming:** A texture refused for want of memory was never asked for again: it stayed black, or at its
  coarser levels, until the game loaded it anew. It is asked for again by itself once there is room, one at a time and
  at least half a second after a refusal, and ends as sharp as it would have been (`COROQ_TEXTURE_ASK_AGAIN=0`).
- **Upscaling and frame generation:** With DLSS 5 in use, Restart in F10 brought the game back without it: the run
  before was taken for one that had ended badly.
- **Upscaling and frame generation:** On a card with too little memory for it, DLSS 5 was loaded and taken off again
  every few seconds, with a hitch each time. A size already loaded once now comes back only where 256 MB stay free
  beside it, which it must have to stay, and each return that still does not last doubles the wait before the next one,
  from 300 frames to 4,800. Another DLSS 5 working size, or DLSS 5 turned off and on again, starts from 300. Where
  Windows has moved its memory off the card, it took 80 ms of each frame instead of 4, for up to 18 seconds: it is now
  paused after 8 to 15 such frames, one to two seconds, unless they are the first it draws.
- **Upscaling and frame generation:** With FSR or XeSS, the first picture after a stop of more than a second could still
  hold a trace of the one before it. The upscaler's history now starts again there, as that of DLSS already did.
- **Memory and streaming:** A video memory budget that Windows gives as 0, which can happen for a moment, was taken for
  a full card. The last one known stands in for it, or the size of the card.
- **Game (controls):** The camera stayed without the mouse until the game restarted after an overlay that opened and closed
  in less than a second, or after one that took the mouse several times in a row. The mouse is now looked after for the
  whole session: it is taken back within a second once nobody holds it, five at most, and asked for less and less often
  from a program that keeps it (`COROQ_MOUSE_RAW_RECLAIM=0` turns this off).
- **Game (controls):** The movement of the mouse was lost when a picture took more than 100 ms: after a hitch, the view
  had not turned by what the hand had done. It now turns at the next picture, for hitches of up to 250 ms, and what the
  mouse does in a weapon wheel no longer waits for the camera.
- **In-game menu:** The simple and band views of F9 went on showing a memory alert that the player had closed with F11.
  They now leave it out for the rest of the session; the advanced view still says it.
- **Engine and performance:** `XTaskQueueGetPort` took a null queue for the process's own queue. It now refuses a null
  queue, an unknown port and a null result, as the console does.
- **Diagnostics:** With Reflex on Auto, the log said that the graphics card was 0% busy when the driver had given no
  reading. It now says that the load is unavailable.
- **Diagnostics:** `COROQ_PASS_WATCH` counted only the dispatches whose size the title gives directly, and said that most
  of the reflections' programs never ran. It now counts those whose size the card writes too.
- **Diagnostics:** `COROQ_CARD_EMULATE_MB` bounded the memory a run may take, but the choices made from the size of the
  card (upload memory on the card, whole geometry buffers, the masks of the upscaler) still followed the real one, so
  the simulated card held more than a true one. They now follow the simulated size.
- **Diagnostics:** On a nearly full card, the log said every second that memory was being given back, even when none was.
  It now says which of the two it is, and repeats the second every ten seconds at most.
- **Diagnostics:** The log gave millions of megabytes waiting for a command list the game left open: a buffer held in many
  places was counted whole each time. It is now counted once, when nothing else holds it.
- **Diagnostics:** The blocks of the PC's memory made for the geometry that finds no room on the card held the game while
  the log counted none. They now count among those made with the game waiting, and their number and size are given.
- **Launcher:** An update whose archive another program held or took away, as an antivirus can, was said to be damaged.
  The launcher now says that Windows did not let it read or write a file, and no longer downloads by itself an archive
  that was held or taken away twice; the button still does.
- **Launcher:** Reports kept a part of IPv6 addresses written in short, or all of them (`2001:db8::42`, `::1`,
  `fe80::1%12`). Every form is now masked, and times and names of modules stay readable.
- **Game (saves):** A save that the game sent while it was closing, or that an antivirus held for more than 5 s, could
  be left unfinished; the save before it stayed whole. The exit now waits for it a second time, just before the end.
- **Game (saves):** A save folder of the first layout, put back by hand where the game already had a save of that name, was
  deleted at the next start without a look at its content. Unless it holds the same files, it is now kept aside, whole, as
  `<folder>~old`, and the game goes on with the save it was using. A folder that also holds files the game did not write
  is kept aside too once its save is converted, and one whose place is taken by another save is left where it is.
- **Game (saves):** A save of the first layout that another program held as the game listed its saves was converted at a
  later list, and its old folder deleted: a new game begun meanwhile under the same name could replace it. Such a file
  is now waited for, up to a second and a half, and a folder converted after a list without it is kept, as
  `<folder>~old`.
- **Picture:** On screens wider than 16:9, the choices that open beside an object (coffee machine, fridge, shop counter,
  petrol pump, car boot) were moved and cut when the game's safe zone was under 100%. They now have the whole screen,
  and the prompts stay where they were (`COROQ_UI_FIT=0` turns this off).
- **Game (controls):** L2 and R2 of a DualSense or a DualShock 4 held all the way down could stop just short of the full
  value, which the game only takes at exactly 100%. The end of the travel now gives 100%, and the rest of it stays even.
- **Engine and performance:** The engine looked for controllers other than Xbox's and PlayStation's every millisecond,
  even when there was none. It now looks 62 times a second until one is there, and reads it every millisecond then.
- **Launcher:** Coroq's NVIDIA profile was said to be missing or changed, and administrator rights asked for, as long as it
  did not name the two engines that 1.3.0 no longer has. It now only has to name the one there is.
- **Launcher and in-game menu:** When DLSS, FSR, XeSS or frame generation is not available, the reason is given in the
  player's language. It was the engine's own text, in English.
- **Launcher:** Back on the screen after a game, the launcher could still take its window for a minimized one, when
  Windows had not told it so. It then stayed open and still during the next game.
- **Launcher:** With a Windows taskbar that hides itself, a maximized launcher covered the whole screen and Windows took
  it for a full-screen program, so the taskbar no longer came up at the edge. The launcher's windows now tell Windows
  that they are never full screen.
- **Launcher:** `coroq-cli` refused a profile with a name from its own code (`presetBadValue`), and said that a profile did
  not exist when its file was there but could not be used. It now says why, and lists the values a setting takes.
- **Benchmark:** A run ended before its first flight when the game gave no camera at the first request, as happened once on
  the first start of a new engine. The benchmark now asks again for 10 seconds. `virage.dll` is built from its source with
  this second correction, in the same `launcher/scripts/virage-0.7.2.patch`.
- **Game (audio):** Going through the outputs in F10 with the arrows left the sound on the first of them: the game drops
  what it is asked while it opens its sound. The last choice is asked for again until the game takes it, for 10 seconds
  at most.
- **Memory and streaming:** An empty block of the PC's memory is kept twice as long, 160 seconds at most, when one is
  needed again soon after it was given back. Several made together each doubled it, from 10 seconds to 160 at once. They
  now count as one.
- **Memory and streaming:** Past 8 empty blocks, the next were released on the game's own threads. Up to 32, of 256 MB
  in all, now wait for the thread that releases them.

## [1.3.0] - 2026-12-22

The launcher, the performance panel and the in-game menu redrawn, less work for the processor in dense scenes, DLSS 5
settings that apply while playing, and several causes of crashes and freezes corrected.

### Added

- **Launcher:** One Play button for each game. It says what comes first and does it: repair the engine, install an
  update, resume the shaders, then play. The Library, the Overview of a game and the rail say the state of each game
  with the same words.
- **Launcher:** A Performance tab on each game's page, in place of Tools. Live draws the figures of F9 in the launcher's
  window while the game runs, for a second screen, with the frame times of the last minute or the last ten; the panel in
  game can stay closed. Runs groups the benchmark runs that are alike, with their mean and spread, and says how evenly
  generated pictures came, or that frame generation was on and made none. Compare puts two runs side by side, zone by
  zone; the comparison of settings and the blind comparison start from there. Sessions lists the last games.
- **Launcher:** Repair replaces the missing and changed files of an installation; the button only said that it was not
  available. The installed files are compared with the package's list and its SHA-256 sums, the archive of the same
  version is downloaded, and the files are replaced one at a time, never during a game. What was downloaded is kept for
  the next try, a repair cut at any step leaves each file whole, and each refusal says what to do next.
- **Launcher:** First start: Welcome, Your game, This PC, Look and Shaders, with the steps in the side bar. Look offers
  four presets; Shaders shows the preparation as it goes, and can be left. A game is added from its folder, its `.exe`,
  a drop on the window or a search.
- **Launcher:** Saves: several saves exported together, a name for each copy, one copy deleted from its menu, and a
  starting point made from one save. Mods: one list in load order, script hooks included, to reorder by dragging, with
  the reason when a mod did not load. Removed mods can be put back, and a script hook turned off keeps its place.
- **Launcher:** Settings › Updates chooses the channel (stable, beta or test builds) and what happens to a new version:
  download it, only tell, or do not check. A switch there shows What's new after an update, or not. When the check
  fails, it says why: no connection, a refused secure connection, a page that asks for a login, a release without its
  files.
- **Launcher:** Help holds the checks of the PC and of the game, the last times the game stopped, the guides, the logs
  and Report a problem. What the player writes in a report goes into its ZIP as `problem.txt`, masked like the rest.
- **Launcher:** A summary of the PC to paste in a message: versions, card, driver, checks and last session, without a
  name or a path. About names the engine's version.
- **Launcher:** Buttons beside the checks give the page file back to Windows, exclude the shader cache from Windows'
  antivirus, prepare the shaders or repair the engine.
- **Launcher:** Reduce motion, in Settings › General. Windows' own setting is followed too.
- **In-game menu:** F10 is rebuilt around seven pages: Quick settings, Graphics, Display, Controls, Sound, Overlay and
  System. The rows players change most stand on each page and the others are in folds (`COROQ_F10_EXPAND=1` opens them
  all). A search covers every page, folds included (Ctrl+F, or View and a keyboard on the screen). The frame rate stands
  under the list of pages, and the foot names the keys of the device in use, in the language of the menu.
- **In-game menu:** Preset, on Quick settings, sets the whole picture: Console, Balanced for this PC, Quality,
  Performance, PS5 Pro, two for the RTX 5090, and the player's own. Undo puts back what was there. A setting changed
  afterwards reads Custom, with the number of changes, Revert and Save. Only Console and PS5 Pro change the frame rate
  limit. The launcher lists the same presets.
- **In-game menu:** Changes that need a pause or the next launch wait in a bar at the foot of the menu, with Apply,
  Restart now and Discard, and the help beside them lists each change with its new value. Once a change is in force, its
  row gives the frame rate before and after it. On Graphics and Display, holding C or LT hides the menu and leaves the
  selected row over the game.
- **In-game menu:** The performance panel (F9) is redrawn. The simple view has the frame rate in large figures, the
  curve of frame times, the 1% low, the milliseconds of the processor and of the graphics card, the one that holds the
  frame rate back in orange, and the video memory. One sentence under them says what is wrong and what to do, and a
  figure that is not known is left out. Without a background, words and curve keep a dark edge. Large figure chooses the
  displayed or the rendered rate, and the other one stands under it while frame generation runs. The advanced view adds
  the 0.1% low, the longest frame, the hitches, the main uses of video memory, the memory of the PC, each step of the
  picture from the render size to the screen with the card time of DLSS 5 and of frame generation, and the versions.
- **Upscaling and frame generation:** DLSS 5 (experimental, RTX 50, off by default): every choice applies while playing.
  A strength from 20 to 100 % (`COROQ_DLSS_NR_STRENGTH`) and one to three passes (`COROQ_DLSS_NR_PASSES`), one on cards
  with 8 GB. Auto (`COROQ_DLSS_NR=auto`) lowers the working size to 75, then 50 % when frames are late because of the
  card, and goes back up once the next size fits. The Natural style is the default.
- **Upscaling and frame generation:** The card time of DLSS 5 and of frame generation is measured apart from the game's
  own. `COROQ_CARD_WAIT_SPLIT=0` turns the measure off, and Auto then keeps the size chosen.
- **Upscaling and frame generation:** `COROQ_UPSCALER_SCALE` takes the name of a mode (`quality`, `balanced`,
  `performance`, `ultra performance`, `dlaa`, `custom`) as well as a share from 0.33 to 1.
- **Picture:** An option that removes the black bars of cutscenes and of the idle camera, from the next launch
  (`COROQ_CUTSCENE_BARS=0`).
- **Picture:** `COROQ_SHADING_RATE=1` follows the game when it asks for one run of its pixel shader for several pixels,
  on cards that can; the edges of objects keep their full detail. Off by default.
- **Game (controls):** DualSense (experimental, off by default): PS5 haptics, in Controls, plays the haptic sounds of
  the PS5 version on the pad's actuators, by USB or over Bluetooth, at the vibration intensity chosen for the pad. The
  game mixes these sounds but plays them nowhere. Over Bluetooth, the vibration of the motors then goes to the actuators
  too. Auto wants a DualSense connected before the game starts and a Bluetooth link that is fast enough; On asks for
  neither (`COROQ_DS_PS5_FEEL`).
- **Game (controls):** Planes and helicopters: A and D turn the aircraft with the game's own yaw, without pressing the X
  and B buttons that the phone uses too. Roll left, Roll right and Fire in flight can have their own keys, and Yaw on LB
  and RB does the same for a controller. `COROQ_FLIGHT_YAW=0` goes back to the buttons.
- **Command line and MCP:** `coroq-cli doctor` reads the same checks as the launcher, with rows for the engine's files,
  the shaders and the antivirus.

### Changed

- **Launcher:** The window is drawn again: the page goes up to the top edge under the caption buttons, the rail lists
  the games with their state, and every page, sheet and list is made of the same parts, with the keyboard and the
  controller. Escape goes back to the library from every page. Windows' contrast themes are followed. Sizes are in GB
  and MB, times in hours and minutes, dates as each language writes them.
- **Launcher:** Play waits for the Essential shaders only, at both levels. The rest is made in the background at low
  priority and gives way to a game. Prepare, then play waits for the level chosen and can be cut short; Pause holds
  until Resume, over a restart too, and Cancel keeps what was made. A first run gives its time as a range.
- **Launcher:** Shader Preparation and Warm-up are both called shaders, in the launcher, the command line, the MCP
  server and the guides. Commands, options and JSON keys keep their names.
- **Launcher:** Game settings is built from the same table as F10: same pages, order, names and presets on both sides.
- **Launcher:** Settings is seven pages beside a search. Each setting stands in one place, and those of a game are on
  the game's own page. Shaders and storage gives the real size of each folder and what can be deleted. Privacy holds the
  switches of the Discord activity, on by default as before. The page of the agents says what they may do, through which
  tools, and what they did.
- **Launcher:** Intro movies are skipped by default. The engine already did so on its own, but the launcher wrote Off in
  every new settings file, which counted as a choice. The first start takes that Off back once, and an Off chosen
  afterwards is kept. The switch is Skip intro movies, on the System page of F10 and of Game settings.
- **Launcher:** When the game stops, the launcher says what happened and what to do in the player's language, and keeps
  the engine's own line in the details.
- **Launcher:** An update that makes the shaders again says so before it is installed, with the time it takes.
- **Launcher:** The automatic check for updates waits for the end of a game, a benchmark or a preparation, instead of
  downloading and unpacking on the disk the game reads. A download under way stops at the next block and goes on
  afterwards. Check now is not held back.
- **Launcher:** The archive of an update or of a repair can be kept with the release of the forge instead of the
  `downloads` branch. The launcher asks the branch first, then the release of the same tag, at an address made from that
  tag alone; the SHA-256 that the archive must match comes from the branch in both cases.
- **Launcher:** The portable archive of a release and the update are one file. The files stand at its root, and it holds
  `CoroqSetup.exe`, which an installed copy needs to uninstall. Repair and updates tell an installed copy from a portable
  one by the uninstaller's own files, no longer by `CoroqSetup.exe`.
- **Launcher:** What's new reads the notes of the package, so it needs no network, and adds those of the update feed.
  After an update one notice comes: What's new, or a short message that opens it when it is turned off or has to wait
  for a game, a task or a question to end.
- **Launcher:** The checks give one figure for the memory a game asks of Windows: 34 GB, RAM and page file together. It
  is the largest of 57 sessions recorded on one PC with 62 GB of RAM and a 16 GB card.
- **Launcher:** At its first start the launcher speaks Windows' language, or the one picked in Setup.
- **In-game menu:** Notices come one at a time, in two lines that say what happens and what to do, at the top center;
  the states of the shaders, of the world and of a frozen picture stand at the bottom right. None shows with F10 open or
  during a benchmark, none covers F9, and a notice does not come back within ten minutes. The start window and the
  loading curtain are one picture at one place: the logotype, a bar, a sentence and the time left.
- **Engine and performance:** Less processor time to record a frame. The feed of the graphics heap no longer takes one
  lock for every thread (`COROQ_FED_HEAP_UNLOCKED=0`): in three measured drives through the city, before the change, the
  threads together waited 11 to 14 ms for it in each frame. Known views are read without the view table's lock
  (`COROQ_VIEW_TABLE_SHARED=0`), descriptors written in a row are counted together
  (`COROQ_DESCRIPTOR_COARSE_STRIPES=0`), and a reader that meets a write gives way four times before it sleeps
  (`COROQ_RECORD_YIELDS=0`).
- **Engine and performance:** Less asked again from one draw to the next: a texture only after a write of that texture
  (`COROQ_TEXTURE_OWN_WRITES=0`), a depth texture kept ready until the list writes a texture
  (`COROQ_DEPTH_READ_STICKY=0`), the views of a buffer object only once the game has opened it, and how a compute
  program is dispatched once per pipeline.
- **Engine and performance:** Less copied to the graphics card: only the pages the game wrote of a buffer object
  (`COROQ_BUFOBJ_DIRTY_UPLOAD=0` sends it whole) and, without Resizable BAR, the draw records of a frame as one copy
  (`COROQ_FEED_COALESCE_GAPS=512`). The game's own loop that writes the processor's cache back is skipped where its
  bytes are already taken (`COROQ_SKIP_TITLE_CLWB=0`).
- **Engine and performance:** Command lists reach the graphics card sooner: writes into the graphics heap go on until
  the submission is sent (`COROQ_FED_HEAP_LATE_CUT=0`), idle copies are swept after it, a list's draw state is no longer
  copied, and what a submission touches is noted only while the compute queue runs.
- **Engine and performance:** The simulation keeps its cores while textures stream in: fewer storage workers decode
  while the game simulates its frame, half of them at first on processors with six cores or fewer, and no read is held
  back more than 50 ms. `COROQ_DSTORAGE_SIM_CAP=0` lifts the limit. On hybrid processors, part of the memory refresh
  threads leave the performance cores (`COROQ_ECORE_BACKGROUND=0`).
- **Engine and performance:** Pipeline workers held back for want of memory at start come back as soon as a trim frees
  some (`COROQ_PIPELINE_RECOVERY=0`).
- **Engine and performance:** Loops of the game itself run faster: the visible objects of a view are chosen and what a
  job waits for is counted eight at a time with AVX2 (`COROQ_NATIVE_LOOPS=0`), and the bit that marks a streamed texture
  as used is written only when it is clear (`COROQ_READ_BIT_FIRST=0`).
- **Engine and performance:** Ready jobs can be published sixteen at a time (`COROQ_JOB_PACKETS=1`, off by default).
- **Engine and performance:** The simulation can be cut by the number of its objects (`COROQ_SIM_PIECES=1`, off by
  default).
- **Engine and performance:** The second copy of a depth texture is no longer made when no shader ever looks at it
  (`COROQ_TWIN_VIEWED_ONLY=0`).
- **Upscaling and frame generation:** The game's own masks for glass, particles and moving lights are drawn and handed
  to the upscaler that reads them: both to FSR, the reactive one to XeSS (`COROQ_XESS_MASK=0`), and to DLSS only when
  asked (`COROQ_DLSS_REACTIVE` for Super Resolution, `COROQ_DLSS_RR_MASK=bias` for Ray Reconstruction).
  `COROQ_UPSCALER_MASKS=0` leaves them out.
- **Upscaling and frame generation:** With XeSS chosen outside Intel cards, Reflex or Anti-Lag 2 works until XeSS makes
  frames, and Xe Low Latency only while it does. `COROQ_XESS_CARD_LATENCY=0` keeps Xe Low Latency all along. F10 and the
  launcher name the one at work.
- **Upscaling and frame generation:** A game started with frame generation off presents through Coroq, also when XeSS
  or, on RX 9000 cards, FSR is the generator. Intel's or AMD's own swap chain is made only when frames are generated
  from the start; `COROQ_XESS_SWAPCHAIN=1` and `COROQ_FSR_SWAPCHAIN=1` make them at every start, as before. In three
  runs of 1.2.9 downtown on one PC, Intel's cost about 2 FPS out of 49. Turned on while playing, frame generation uses
  DLSS or FSR at once, and XeSS from the next launch.
- **Picture:** Free-roam rain is on by default, and the sky, the light and the temperature follow the rain. A settings
  file without the choice gets it once; a choice made is kept. `COROQ_RAIN_FIX=0` turns it off.
- **Picture:** Tree quality at High and Ultra, held at the game's own until now, keeps the detailed trees 1.5 and 2
  times farther. Nothing changes at the default. `COROQ_TREES_ABOVE_RETAIL=0` holds it again.
- **Ray tracing:** Ultra global illumination runs only with its guards: probes 32 pixels apart unless the spacing says
  otherwise, and the filter passes and atlas that keep outdoor fog from turning white. It stays off by default
  (`COROQ_RT_GI_ULTRA=1`).
- **Memory and streaming:** PCs with 16 GB of memory: a shortage is judged everywhere on what Windows can still commit.
  Upload memory is made ahead again, the caches and the textures kept ready stay in use, and F9 no longer says for a
  whole game that PC memory is almost full. `COROQ_RAM_PRESSURE=physical` brings back the rule on free RAM.
- **Memory and streaming:** PCs with 16 GB of memory: the streaming blocks kept ready hold 192 MB at most instead of 512
  (`COROQ_PAGER_WARM_SMALL_PC=0`). On any PC, the idle buffers of texture reads go back while memory is short, 32 MB a
  second.
- **Memory and streaming:** PCs with 24 GB of memory or less: the translated code of a shader goes back to Windows
  thirty seconds after its last use, and is read again from the shader cache when a pipeline needs it
  (`COROQ_SHADER_CODE_RELEASE=0`). In the sessions counted on one PC, this code took 486 to 503 MB.
- **Memory and streaming:** Cards with 12 GB: render targets that lie over one another in the game share their memory,
  as on smaller cards (`COROQ_ALIAS_SHARE=0`); FSR Ray Regeneration turned on while playing then waits for the next
  launch. That memory is cut into blocks of 512 MB at most, so that Windows can move a part of it instead of the whole
  (`COROQ_ALIAS_HEAP_MAX_MB=0`). Once a full card has room again, Windows is told the priority of each block again
  (`COROQ_RESIDENCY_AGAIN=0`).
- **Memory and streaming:** The room of a paused upscaler, frame generation, Frame Warp or DLSS 5 is kept on the card
  until it comes back (`COROQ_FEATURE_ROOM=0`).
- **Memory and streaming:** Reads the simulation waits for go first (`COROQ_DSTORAGE_BARRIER_PRIO=0`,
  `COROQ_DSTORAGE_LAND_PROTECT=0`), and a texture read that cannot finish holds back its own address only
  (`COROQ_TEXEVENTS_DEFER_BLOCKED=0`); a wait of 2 s for one is written to the log once (`COROQ_TEXEVENTS_WAIT_LOG=0`).
  Streamed pieces are copied without the kernel (`COROQ_PIECES_READ_IN_PLACE=0`), and decoded blocks reuse their buffers
  (`COROQ_INFLATE_REUSE=0`).
- **Memory and streaming:** PCs with more than 16 GB of memory keep up to 2 GB of streaming memory ready for the next
  request (`COROQ_STREAM_KEEP_COMMIT=0`).
- **Memory and streaming:** The decoded data store trims its oldest records at launch only, never while playing, and
  leaves a tenth of the disk free, between 12 and 16 GB.
- **Memory and streaming:** The decoded data store keeps textures only. The other files it held, up to 8 GB, made neither
  loading nor play faster in the same flights with the store full, empty and without them, and writing them made the first
  load longer. A store that has some starts over at the next launch, which gives the space back
  (`COROQ_DSTORAGE_STORE_ZLIB=1`).
- **Shaders:** While the game loads, a PC with 16 GB of memory makes pipelines with four compilers instead of one or
  two, as long as 1 GB of RAM is free (`COROQ_PIPELINE_SMALL_PC=0`).
- **Shaders:** A translation kept in the cache is named by its content, no longer by the release and the translator's
  settings, and the engine carries the digests of its own for each kind of card: later updates translate again only what
  changed. Code meant for one card maker no longer counts for the other cards. A program is translated in fewer passes,
  with the same result.
- **Shaders:** The shaders are prepared again once after this update. Until now every new build asked for it; later
  updates do so only when they change what prepared shaders depend on: the translator, the code that makes pipelines,
  the defaults of a card or the replacement shaders. `coroq-engine shader-key --print` gives the key of all that, which
  the package carries in `native/build.json`. Under a new key the cache stays in place and keeps what still serves, and
  on NVIDIA cards the driver's cache of the game is emptied once, before the preparation fills it again.
- **NVIDIA:** When the driver's shader cache holds a second file of 1 GB or more, it is opened while the game starts
  instead of in play. The start window stays until this is done and says so after two seconds
  (`COROQ_DRIVER_CACHE_WARM=0`).
- **NVIDIA:** DLSS 5 recognizes the RTX PRO 5000 with 48 and 72 GB, leaves the files beside its model replaceable while
  the game runs, and says when NVIDIA's runtime could not start it.
- **AMD:** RX 6000 cards: true and false values stay within one block of a shader (`COROQ_AMD_LOCAL_LANE_BITS=0`), and
  in one shader of the global illumination a value that several branches need is made once (`COROQ_AMD_PLACE_VALUES=0`).
  The driver of these cards turned the former code into a much slower form.
- **Intel:** Boost is no longer offered with Xe Low Latency: Intel's runtime does not support it yet.
- **Benchmark:** The render scale and DLSS 5 count when two runs are compared, in the launcher and in the `differences`
  of the command line.
- **Command line and MCP:** A command that changes something asks in the terminal where it was typed, in the launcher's
  language: `y` allows, anything else refuses. It opened a dialog elsewhere on the screen and waited two minutes. A
  script without a visible terminal still gets the dialog, a locked session is refused at once, and saving a profile no
  longer asks when the player runs it. An agent is asked as before.
- **Benchmark:** In the game, a run shows a card while it loads, only the time left while it measures, and its result
  for ten seconds. The full size keeps the advanced view of F9, with the run above it.

### Removed

- **Launcher:** Settings that nothing read, among them the launcher's custom hardware profile. A settings file of an
  earlier version stays valid.
- **Engine and performance:** The engines built for AMD Zen 4 and Zen 5, and `COROQ_CPU_VARIANT`, which chose between them.
  They were no faster than the standard one, even on a Ryzen 9 9950X3D in a scene held back by the processor
  (51.36 against 51.42 frames per second). `coroq-engine.exe` serves every processor.
- **Engine and performance:** `COROQ_INDIRECT_LENT`: its behavior is the only one left.
- **Launcher:** `COROQ_TRAY_LABEL`, `COROQ_PREP_UPDATE_NOTICE`, `COROQ_SAVE_LIST_THEME` and `COROQ_SHAPE_ROW_MAIN`,
  whose parts of the old pages are gone.
- **Launcher:** `COROQ_MODS_GUIDE_INTRO` and `COROQ_MODS_EMPTY_REFRESH`, of the former Mods page.
- **Launcher:** `COROQ_GRAPHICS_GOAL`: the presets of the whole picture take the place of the goals.
- **In-game menu:** `COROQ_PANEL_ONE_LOW` and `COROQ_OVERLAY_TITLE_AA`, of the former panel.
- **In-game menu:** `COROQ_F10_RATE_AT_ONCE`, of the former menu.
- **In-game menu:** `COROQ_VRAM_LABEL`, of the former notices.
- **Benchmark:** `COROQ_BENCH_WINDOWS_TIME`, `COROQ_HISTORY_FOOTER`, `COROQ_BLIND_WIDE` and `COROQ_BENCH_WAIT_NOTICE`,
  of the former pages.

### Fixed

- **Engine and performance:** The game ended its own run when no frame came for 30 seconds, as in a long loading on a
  busy PC. Its watchdog is fed for up to 120 seconds, and a stall past 20 seconds is written to the log
  (`COROQ_STALL_LEASE=0`).
- **Engine and performance:** The game could end at its start when it drew the loading screen before the pools it takes
  from were made. The draw waits for them (`COROQ_LOADING_DRAW_WAIT=0`).
- **Engine and performance:** The picture stopped for good when a frame had more render phases than the 128 places of
  the game's queue, which dropped the one that did not fit. It now waits for a place (`COROQ_PHASE_QUEUE_WAIT=0`).
- **Engine and performance:** Freezes of several seconds, or for good, when many threads waited for their turn in one
  job queue and held every core. After 128 tries they sleep (`COROQ_JOB_QUEUE_YIELD=0`).
- **Engine and performance:** The game wrote past the end of its own lists and ended a little later: the objects of a
  view past 47,500 entries (`COROQ_SCENE_QUEUE=0`), and the records a frame gives back past 40,000, which trees drawn
  farther can reach (`COROQ_RELEASE_LISTS=0`). Both lists have more room.
- **Engine and performance:** The game ended when it read a part that a character, a vehicle or an interior does not
  have, or a type its tables do not hold. The answer is now an empty one; `COROQ_ENTITY_FAULT=1` ends the run as before
  in three of these cases.
- **Engine and performance:** Long sessions could end in the job that recycles the entries of the world table, when a
  link of a chain held a count or a flag instead of an address. The chain stops there.
- **Engine and performance:** Two threads of the game could free the same asset at once while loading, and end it. One
  pass runs at a time (`COROQ_ASSET_PASS_TURNS=0`).
- **Engine and performance:** The game ended its own run when it unloaded content while one of its objects was still
  loading, referenced or needed by another one, for example when a save is loaded or the game mode changes. The object
  stays in memory and the unload goes on (`COROQ_REGISTRY_RELEASE=0`).
- **Engine and performance:** The game could end or stand still when two of its threads took the same block for the
  dented body of a vehicle. The old blocks are given back and the new ones taken in one hold of the lock
  (`COROQ_VEH_LOCK=0`, `COROQ_POOL_WALK_GUARD=0`).
- **Engine and performance:** Values the game reads back from the card, such as the light of the scene or the height of
  the water, could miss the last writes of a shader.
- **Game (audio):** The game closed about fifteen seconds after its start, or after a change of output, when no output
  took its sound: its mixer kept a lock for good.
- **Game (audio):** No sound with an output that refuses spatial sound, as some virtual ones do. The same output is
  asked in stereo, then the other ones, headphones first, and the game says which one plays. `COROQ_AUDIO_PROXY=0` keeps
  the game's own behavior.
- **Game (audio):** Center, bass and rear speakers of a 5.1 output silent while a headset, or a controller by USB, is
  plugged in elsewhere (`COROQ_AUDIO_ALL_SPEAKERS=0`).
- **Picture:** Textures were read one to two levels too coarse, so clothes, lettering, tires and roads looked blurred: the bias
  the game sets for its upscaler, `log2(render / output) - 1`, was dropped since 1.2.7. It is passed on again.
  `COROQ_SECOND_LOD_BIAS=soft` gives one level less, which shimmers less on fine patterns; `0` drops it.
- **Picture:** The depth bias of a 16-bit target is scaled to the format used here (`COROQ_D16_BIAS=0`). This entry said
  that shadows of headlights and lamps no longer ripple: none of the game's pipelines asks for such a bias, so nothing
  changes on screen.
- **Picture:** HDR: on a screen dimmer than the game's Highlights setting, 1,000 nits unless changed, everything between
  the two was cut to white. The game draws for the smaller of the two, 400 nits at least (`COROQ_HDR_FIT_SCREEN=0`).
- **Picture:** A frame presented before the game's late write-back could be drawn from data two or three frames old,
  shadow matrices included. The present sends that data itself (`COROQ_PRESENT_SEALS_HEAPS=0`).
- **Picture:** Windows of buildings, near ones included, and distant lamps could all be the same white at dusk and at
  night: their 16-bit material numbers came back just under the integer, and the material before was taken. Each has its
  own again, and some windows are dark.
- **Picture:** Bright and dark specks could flash on wet roads, puddles and mirrored roads under headlights and street
  lamps: their materials took gradients inside a branch. The correction one program had reaches every road of that kind
  (`COROQ_ROAD_GRADIENTS=0`).
- **Picture:** Windows, windshields and other glass black when the camera is under water.
- **Picture:** Flowers and other small things near the player could vanish for one picture, because the far corners of
  the view were computed in single precision.
- **Picture:** The scene that turned brighter or darker at once when the phone came out or went away.
- **Picture:** Objects could stay hidden for their whole fade, then pop in or out, when a second version of their
  pipeline was refused. Hair could flicker at a low frame rate, when a released texture was still taken for one of its
  color tables.
- **Ray tracing:** FSR Ray Regeneration lost its history as soon as the camera turned a little fast, and reflections
  went back to noise.
- **Ray tracing:** With global illumination on Low, the light kept nothing of the frames before, so indirect light could
  crawl with grain (`COROQ_GI_LOW_HISTORY=0`).
- **Upscaling and frame generation:** DLSS 5 came back after a pause as soon as its textures fitted, went over the video
  memory with its model and paused again. It waits for the size its model was measured at.
- **Upscaling and frame generation:** After a pause, DLSS 5 waited until Windows could commit 4,096 MB more, so it
  stayed off for the rest of the session on a PC whose page file was full. It now asks for what its model took at its
  first load, and the log says which memory is short, and by how much.
- **Upscaling and frame generation:** Beside Ray Reconstruction, an idle Super Resolution that had come back quickly
  once stayed in video memory until the game closed, even on a full card. It is kept for 1 to 10 minutes, and 15 seconds
  on a full card.
- **Upscaling and frame generation:** Xe Low Latency refused a sleep after each loading screen, and two or more markers
  a frame with it. Its frames have numbers of their own.
- **Memory and streaming:** Video memory kept by the old render targets after a change of resolution or upscaler
  (`COROQ_POOL_SLOTS_LET_GO=0`).
- **Memory and streaming:** Texture heaps made ahead went back each time Windows was short of commit while the card's
  budget moved: 32 of 65 in nine minutes of one benchmark, where the game's own thread then made 31, the longest in 114
  ms. They stay until the card is past its target or Windows nearly out of commit (`COROQ_VRAM_HYSTERESIS=0`).
- **Memory and streaming:** Cards with 8 or 10 GB: rainbow stains could appear at night after a settings change made
  while the card was nearly full, when packed float targets lay over targets of another format
  (`COROQ_ALIAS_OWN_ALIKE=0`).
- **Memory and streaming:** Cards under 10 GB: F10 wrote `game` in the settings file when the texture budget was put
  back to its first choice, and the budget no longer went down while the card ran short of memory. That word counts as
  no choice now, which F10 calls Adaptive; `COROQ_TEXTURE_BUDGET=game` still keeps the game's own budget.
- **Memory and streaming:** Heap writes, table entries and constants lost when no upload memory was left. They are sent
  or asked for again.
- **Memory and streaming:** On a PC with 16 GB of memory, the driver's shader cache no longer left RAM when RAM ran out:
  the one trim allowed was refused while the game loaded and still counted as done. A trim counts only once accepted,
  and two are at least ten minutes apart (`COROQ_DRIVER_CACHE_PRESSURE_RETRIM=0`).
- **Shaders:** On a PC with too little free memory to read the driver's shader cache at the start, the two small pipelines of the
  indirect draws were made at their first use in the world, where the driver could stop the game to read it. They are made
  during loading.
- **Shaders:** A compute pipeline that two shaders share counted as not prepared, and a notice of possible stutter came
  at every start.
- **Shaders:** Three kinds of shaders that a driver could refuse, which left their draws out: a branch to the next
  instruction, two inputs of the same barycentrics, and a mesh shader that declared group memory it never used. A loop
  whose way back is shared with the one inside it now has a limit too, and cannot hang the card.
- **Shaders:** An engine built without DXC had empty files in place of nine shadow and lighting shaders and of the one
  that copies positions, and took slower paths. Their compiled form is now kept with the sources.
- **Game (controls):** An overlay that takes the raw mouse input, gives it up when it closes and keeps its window open left the
  camera without the mouse from its second closing until the game restarted. The mouse is taken back each time.
- **Game (controls):** The mouse wheel turned back quickly brought up the wrong weapon first. The first step back drops
  the notches that wait, and the game sees each notch.
- **Game (controls):** At pool, a push straight along one axis, as the keyboard gives, did not move the cue ball.
- **Game (controls):** Keys and colors of the settings file are read as hexadecimal digits only, in the engine as in the
  launcher.
- **Game (saves):** A folder made by hand among the saves of a player, such as `Backup`, was taken for a save in the
  layout of old versions and moved to the present one: its files with no dot in their names went into a save named after
  the folder, and the folder was deleted with everything else in it, subfolders included. It happened whenever the game
  opened or listed its saves. Only a folder that holds the `.display` file of the old layout is moved now; the others
  are left alone and named once in the log.
- **Game (saves):** A copy of a save's folder made in Explorer was read as a second save of the same name: the game was
  given both, the copy took some of the space each player has for saves, and its older versions were removed. A folder
  counts as a save only under the exact name its manifest gives.
- **Launcher (saves):** The launcher lists, replaces and deletes a folder as a save only where the game keeps its saves and
  under the exact name its manifest gives. A copy made by hand was listed as one more save, and deleting a copied version
  folder put beside the saves deleted the folder that holds them all; an import could go into a copy of that folder.
- **In-game menu:** The performance panel could name the wrong limit: the card from 80 % of the frame's time, when more
  work for it lengthens the frame only from about 93 %; the PC's memory while RAM was still free; the processor while it
  waited as long as the card, under V-Sync for instance, or while the card worked on another of its queues; the card or
  the processor while a frame limit held generated frames. The processor's time was the time spent submitting; it is the
  frame's time less its longest wait.
- **In-game menu:** The Controls page, in F10 and in the launcher, gave keys their English names in every language. They
  have the names of the player's language now, the same as at the foot of the menu, and the arrows are drawn.
- **Launcher:** The button that prepares every game only opened a page; a run was started again and again while another
  engine stopped its count; Hide in the tray had the icon of Details.
- **Launcher:** The launcher could close when the engine gave no count of the shaders to prepare. It says that the
  engine stopped while preparing them.
- **Launcher:** A refused game folder, a refused update and a damaged copy of Setup say what to do next, and an update
  that was undone says why in plain words. Virtualization-based security is reported only when a hypervisor runs.
- **Launcher:** When the engine cannot prepare shaders on a PC, the reason comes in the player's language instead of the
  engine's English text.
- **Launcher:** Reset to defaults left many settings as they were, and was grayed out when only those had changed. It
  covers every setting of the graphics file, the controls, the panel, the add-ons and this PC's memory limits. Language,
  console, keys, buttons, saves and mods stay.
- **Launcher:** Saves: the copies the player made or named were cleared away like automatic ones, and pinned ones too
  when their list could not be read. They stay until the player deletes them.
- **Launcher:** Saves: an automatic copy that failed kept the game from starting, or lost the restart asked for in the
  game, and a copy to the player's own folder failed without a word. The game starts, the launcher says that the saves
  were not copied and why, and the folder is tested when it is chosen.
- **Launcher:** Exporting saves and photos, naming or checking a copy and renaming a player profile did nothing while a
  game ran. They work, and what has to wait for the end of the game, such as a new copy or a new game, says so.
- **Launcher:** A photo exported over another file lost it when the new one could not be written, and a mod replaced by
  a newer one was taken out in the same case. Both keep the former file until the new one is there. No storage folder
  could be chosen while the drive of one game was unplugged.
- **Launcher:** Settings that could not be written were lost without a word, then opened the crash window when the
  launcher closed. The launcher says so once, and writes everything again at the next change.
- **Launcher:** A switch of the NVIDIA driver kept its new position when Windows' prompt was refused. The antivirus
  exclusion was said to be active after the shader folder had moved; excluding the new folder now gives the old one
  back. Copying the configuration of an agent could freeze the window for good.
- **Setup:** Windows could list Coroq twice, since the installer of 1.2.7 used another identifier, and uninstalling the
  older entry removed the program. The installer, Setup and the launcher remove the second entry of their own folder,
  and an online update writes its version in the list.
- **Setup:** A launcher hidden near the clock and an open `coroq-cli` are closed instead of waited for in vain, a folder
  that already holds Coroq is updated instead of getting a second copy inside, and Setup asks to close another copy only
  when one really runs.
- **Setup:** An update never removes Coroq Setup, even when its package lacks it. A copy at the root of a drive starts,
  repairs its files there and says why it cannot update itself.
- **Setup:** Setup left the installer it unpacks, 349 MB in 1.2.9, in the temporary folder: the launcher removed it
  after a day, and nothing did after a failed installation or an uninstall. It is deleted as soon as it has ended. Setup
  also checks the room on the drive of that folder before it unpacks, and no longer only on the drive Coroq goes to.
- **Import:** An import put off for later could run at the first start after an update, last longer than the ninety
  seconds an update is given to show its window, and have it undone. It waits for the next start.
- **Command line and MCP:** With `--json` or `--format json`, a wrong argument, an unknown command or a missing launcher
  was told in text. It is one line of JSON on the output. The consent questions were in English when the launcher
  followed Windows' language.
- **Benchmark:** With FSR, XeSS or Streamline making frames, a run recorded the rendered frame rate as the displayed
  one. F9 did the same with FSR on RX 9000 cards.
- **Benchmark:** In about one run out of two, the driver's own compiles counted as zero for the whole run, so a run they
  had disturbed was neither refused nor marked. The engine runs a second process during a game, which watches over its
  end, and the probe took the first one that Windows listed. It now counts both.
- **Benchmark:** A hitch of more than a quarter of a second during the flight could crash the game: the benchmark's script
  carried on from another thread of the game, then went back to the fiber of the first one. `virage.dll` is now built
  from its source with that correction, kept in `launcher/scripts/virage-0.7.2.patch`.
- **Diagnostics:** The refused calls of Reflex are named, and the messages of Intel's runtimes are no longer cut after
  the first 50.

## [1.2.9] - 2026-12-22

Even frame generation, and fewer lost graphics devices.

### Changed

- **Upscaling and frame generation:** Generated pictures follow an even cadence, counted from when the graphics card
  made them. `COROQ_FG_CADENCE=0` brings back the former pacing.
- **Upscaling and frame generation:** On RTX 20 and 30 cards, the DLSS frame generation route loads only when it is
  asked for.
- **Engine and performance:** The phase 11 split across recording threads is off by default. `COROQ_P11_SPLIT=1` turns
  it on.
- **Engine and performance:** The frame pacer works only under a frame limit or vsync; no limit is added by default.
- **NVIDIA:** Prebuilt ray tracing structures are no longer compacted on RTX 50 cards, which could lose the device. They
  use more video memory.
- **Shaders:** Shader Preparation runs again once after the update.

### Fixed

- **Upscaling and frame generation:** Judder with frame generation when the graphics card is at its limit, for example
  with DLSS 5: the game's own picture could be shown right after a generated one.
- **Upscaling and frame generation:** Reflex reads its timings again while the engine's own frame generation runs.
- **NVIDIA:** Every present got a new number after a loading screen, until the game was closed. Reflex could not read
  its latency reports and no longer paused while the processor was the limit. Xe Low Latency refused three calls in
  every frame for the same reason.
- **Picture:** Flicker of lighting, cars and textures with frame generation or when video memory is full.
- **Picture:** Draws skipped while the world loads, when no view slot was left for the lists' own views: objects could be
  missing for a moment. There are twice as many of these slots.
- **AMD:** Lost devices with ray tracing on RDNA 2 cards and with a mesh pipeline on RDNA 3 cards. Top-level structures
  are rebuilt in full.
- **Memory and streaming:** Video memory kept by placed textures after their release. Large releases no longer hold up
  the thread that shows the picture.
- **Launcher:** Discord shows Coroq's name and logo.
- **Launcher:** An update checks its files again before it moves any, and each of its steps can be played again: an
  update cut by a shutdown is finished or undone at the next start. The free space is checked before the download, and
  a refused package is downloaded again only from Check now or once the release changes.
- **Launcher:** The version that a first online update replaces is kept, as with later updates, and Settings › Updates
  goes back to it. What's new stays closed after going back, and the automatic check leaves alone the version the
  player came back from: Check now downloads it again.
- **Launcher:** The import from Kelvaroq copies each file and each save aside, then renames it into place. It never
  merges into a save already played in Coroq, copies nothing while Kelvaroq or its game runs, and starts again after
  a cut.
- **Installer:** An update keeps Coroq Setup in the installation, and Setup reads the list of files in any layout.
- **Command line and MCP:** `coroq-cli config`, `list`, `version` and the other launcher commands print in an
  interactive terminal.
- **Launcher:** What's new and `coroq-cli changelog` show the release notes again, offline. The package ships
  `changelog.json` with the notes of every release in every launcher language, and the launcher reads it when the copy
  in its data folder is missing, older or unreadable. When an online update finds a newer release, its
  `downloads/vX.Y.Z/changelog.json` is kept so What's new shows the coming version's notes.

## [1.2.8] - 2026-12-21

Zen 4 engine, Frame Warp on every shown picture, and DLSS 5 in the package.

### Added

- **Engine and performance:** An engine built for AMD Zen 4 processors, such as Ryzen 7000 and 8000. The
  launcher starts it when the processor and Windows support all of its instructions. Zen 5 processors keep their
  own engine, and other processors the standard one. `COROQ_CPU_VARIANT=znver4` chooses it.
- **Upscaling and frame generation:** NVIDIA's signed DLSS 5 neural rendering library 310.9.16 ships in the package,
  checked by size, SHA-256 and NVIDIA's certificate. DLSS 5 stays experimental, off by default and on RTX 50 cards
  only. The Components card lists it.
- **Launcher:** Import from Kelvaroq: once, at first start, the launcher copies the settings, library and saves left
  by Kelvaroq into Coroq's folders, without overwriting a file. Kelvaroq's own folders are left as they are.

- **Launcher:** Automatic updates from the releases of the Coroq repository on `git.gtahub.st`. The launcher checks at
  start, every 10 minutes while it runs, the tray included, and when its window comes back, at most once a minute;
  Settings › Updates has **Check now**. Each check is one GET of the release information. A newer release is
  downloaded in the background from the protected `downloads` branch at the path of its tag, resumed if it was cut,
  and staged only when it matches its SHA-256 in `SHA256SUMS.txt` and its files match its own file list; the launcher
  then offers to restart, and installs once the game is closed. **Check for updates automatically** turns the checks
  off, `COROQ_LAUNCHER_UPDATES=0` turns the feature off entirely, and `COROQ_UPDATE_SOURCE` points the check at
  another forge for tests. A release that cannot be read without logging in is taken as no update, quietly.

### Changed

- **Upscaling and frame generation:** Frame Warp turns every shown picture, real or generated, about the eye without
  reading depth, and recomposes the interface on each one. Frame generation starts from the picture without the HUD,
  and stick pitch is filtered by default. `COROQ_FRAME_WARP_BACKEND=ngx` uses NVIDIA's warp instead.
- **Upscaling and frame generation:** With Frame Warp on at start, the DLSS frame generation route of RTX 20 and 30
  cards and XeSS frame generation are not loaded. Those cards use FSR frame generation with Frame Warp.
- **Setup:** Coroq Setup has its own application id and leaves other installations alone. Environment variables use
  the `COROQ_` prefix only.
- **Shaders:** The shader and pipeline caches are built anew once, and Shader Preparation runs again.

### Removed

- **Launcher:** `coroq_pq.dll` is no longer part of the package.

### Fixed

- **Upscaling and frame generation:** Artifacts with DLAA, frame generation ×2, Reflex and Frame Warp, most visible in
  fog and haze.
- **Engine and performance:** Shadows that flickered or jumped while the lighting phase ran on several threads. The
  split now keeps the game's order, and it is off by default for now: `COROQ_LIGHTING_SPLIT=1` turns it on.

## [1.2.7] - 2026-12-21

First release of Coroq, a fork of Kelvaroq. Changes are listed against Kelvaroq 0.3.1-test.46.

### Added

- **Engine and performance:** An engine built for AMD Zen 5 processors. The launcher starts it when the processor and
  Windows support all of its instructions, and the standard engine otherwise.
- **Engine and performance:** Native AVX2 versions of four of the game's busiest functions. Each one is used only once
  the game's code is checked to match.
- **Picture:** HDR highlights, shadow depth and brightness, in F10 and the launcher. Left alone, the game keeps its own
  values.
- **Picture:** A Dolby Vision setting. On Auto, the HDR10 metadata is left out while Windows sends Dolby Vision. An
  experimental hold keeps Windows composing the screen.
- **Picture:** First-person view, on foot and while driving, with its own key and field of view.
- **Picture:** Tree distance, up to 400 %: trees and bushes keep their full detail farther away.
- **Picture:** Free-roam rain, off by default. Rain falls again outside missions when the weather is wet, and
  thunderstorms rain instead of staying dry. Missions and cutscenes keep their own weather.
- **Ray tracing:** With Ray Reconstruction on, a setting chooses which shadows it cleans: the game's own denoising, the
  sun's shadows, or the sun's and the lamps'.
- **Upscaling and frame generation:** DLSS 5, experimental and off by default, on RTX 50 cards with NVIDIA's signed file
  and driver 610.88 or later. It reworks the finished picture before frame generation, with any upscaler. Settings set
  its strength, local detail, local tone, faces, working size, model preset, style and automatic mask. It steps aside
  while video memory runs short, and a session that ended while it ran starts the next one without it.
- **Upscaling and frame generation:** FSR version (Auto, FSR 4 or FSR 3.1) and FSR sharpening (its own RCAS, or NIS)
  settings. F10 names the FSR version that will run.
- **Upscaling and frame generation:** DLSS frame generation turns itself off for the rest of the session after two long
  graphics card waits within a minute, instead of stalling the game.
- **NVIDIA:** Two 5090 UltraHQ profiles for a desktop RTX 5090: native 4K with DLAA, or 4K with DLSS Quality, every
  setting at its highest. They show only on that card.
- **Memory and streaming:** A Resizable BAR setting in the launcher. Off stops every use the engine makes of it. On
  NVIDIA cards, it also sets Resizable BAR in the driver profile.
- **Memory and streaming:** A notice when the Windows page file is off or very small, with the advice to let the system
  manage it.
- **Game (saves):** Timed copies of the saves folder, every 15 minutes when the game has saved since the last copy. The
  8 newest are kept.
- **Game (controls):** Sprint, walk, steady aim, mouse sensitivity up and down, free cursor and first-person keys. Aim
  on hold or toggle. Scope, vertical, vehicle and stick sensitivity, and stick curves.
- **Game (controls):** Mouse steering and flying for each kind of vehicle, with bike lean, aircraft roll or yaw, and
  inverted pitch. Steering keys turn gradually or at once, and each kind of vehicle has its own camera return.
- **Game (controls):** DualSense touchpad swipes press the D-pad, and a split click opens Menu or View. The launcher
  shows each controller's type, connection and battery level.
- **Game (controls):** Controller lights: the Xbox button and the PlayStation light bar follow the game's colors and
  glow with strong rumble, and the DualSense player light stays on. Each one is a setting.
- **Game (controls):** Keys, mouse and controller settings can be saved to a file and loaded back, in F10 and the
  launcher.
- **Game:** Screenshots with F12. They and the game's own captures are saved as PNG files in Pictures\Coroq, and HDR
  pictures are tone mapped.
- **In-game menu:** 31 new settings across F10 and the launcher. Picture: film grain, lens flares, field of view on foot
  and in vehicles, and draw distance up to 200 %. Ray tracing: denoiser tuning, Ultra global illumination, experimental
  upgrades for the High tier, Ultra GI probe spacing, hair in sun shadows, and the Ray Reconstruction model and
  reflection denoisers. DLSS 5: strength, local detail, local tone and faces. Controls: walk speed, camera turn speed
  and a first-person key. Sound: audio cores and real-time audio. Engine: skip intro movies, weather fix, rendering
  threads, asynchronous compute queue, Windows file cache, frame queue limit, HDR start refresh, large streaming pool,
  motion repair, and keeping the DLSS upscaler loaded under Ray Reconstruction.
- **In-game menu:** Performance alerts in three modes (Auto, Always, Off). A short note names the setting to change when
  video memory, PC memory or shaders run short. F11 dismisses it, or shows and hides the limit line.
- **In-game menu:** Frame limits in the background (30 or 60 FPS) and for variable refresh rate, just under the screen's
  refresh rate.
- **Launcher:** Troubleshooting rows for the engine's own fixes and switches, each with a short help: render size on a
  16-pixel grid, frame generation pause in game menus, ray tracing hold after loading, compact prebuilt structures,
  indirect draw guard, breakable glass prepass and Wave32 compute on AMD, distant window lights fix, zlib decoder and
  decoded data cache, driver shader cache trim, shared memory pressure, room for world entry, copy heap size, five
  barrier switches, steady water ripples, motion blur with frame generation, background saving, audio decoder rest,
  mouse back after overlays, right click free in vehicles, rain in thunderstorms, distance steps back for streaming, and
  extra streaming memory. A row set by an environment variable says so.
- **Launcher:** A Mods tab in the game's details replaces the Mods page. A switch gives a game its own list instead of
  the common one.
- **Launcher:** PC checks for Resizable BAR, with BIOS steps for each motherboard maker; memory speed; the graphics
  timeout; the game and cache drives; controller remappers; overlays; processor instructions; the Visual C++ runtime;
  Game Mode; power; the display's refresh rate; GPU scheduling; game files and the game version. Memory integrity gets a
  neutral note, not a warning.
- **Launcher:** Saves show progress and play time. Snapshots can be pinned, new saves can be copied to a folder of your
  choice after each session (the 10 newest copies kept), and you can import saves left by other tools, with a backup
  first.
- **Launcher:** Phone photos with PNG export, the latest screenshots on the Saves tab, the last 30 sessions on the Tools
  tab, and a Components card with the version and check state of each upscaler and frame generation library, and Repair.
- **Launcher:** "Fits in video memory": an estimate from the engine and from your last session's peak, with Reduce to
  fit and Undo. Heavy VRAM and Experimental badges on settings rows.
- **Launcher:** Find games looks in XboxGames, Games and the Steam libraries. Desktop and Start menu shortcuts. Play
  once without mods, and Relaunch without mods after a crash with mods loaded.
- **Launcher:** Reduce transparency: solid panels instead of glass, in the launcher and in F9 and F10. It also follows
  Windows' transparency and high contrast settings.
- **Launcher:** Settings > AI agents: what agents may do, family by family; reads with or without asking; the time to
  answer; Install, Remove or Copy for each AI client.
- **Launcher:** A notice before Shader Preparation when free memory is low. `--minimized` and `--tray` start options,
  and a second start brings the open window back.
- **Command line and MCP:** New `coroq-cli` commands: `live`, `stop-game`, `settings set` and `reset`,
  `recommend [--apply]`, `vram`, `doctor`, `crash`, `logs`, `saves`, `mods`, `shaders`, `controls export` and `import`,
  `version` and `open`. Output as `--format json|table|csv`, or `--quiet`. Each change asks first, as in the launcher,
  and keeps a backup.
- **Command line and MCP:** `coroq-cli help <command>`, shell completion for PowerShell, bash and zsh, and
  `coroq-cli mcp --install`, `--uninstall` and `--clients` for eight AI clients, with `--print-config` for others.
- **Command line and MCP:** The MCP server offers 24 more tools: live figures, the game, settings, advice, video memory,
  PC checks, crashes, logs, saves, mods, shaders, keys, version and release notes. It speaks protocol 2025-11-25, with
  output schemas and progress for jobs.
- **Command line and MCP:** Error codes: every error starts with a code, such as `gpu.device-lost`, then says how to
  repair it. `coroq-cli explain <code>` says more, `coroq-cli schema` lists the codes, and `--color auto|always|never`
  and `NO_COLOR` set the colors.
- **Benchmark:** Results carry a failure code and the hook's checksum, and are flagged when other programs used more
  than 15 % of the processor. A route that falls behind reads as slow streaming, not a crash, and
  `coroq-cli bench --json` adds the failure code.
- **Diagnostics:** A log line for each frame-time spike says what the engine did meanwhile. Each minute, lines on frame
  pacing and on the driver's own shader compiles and cache size.
- **Diagnostics:** Each change of render size is logged with its cause, with a matching row in the F9 advanced panel.
  The video memory estimate is logged once the world is drawn and added to the report, with the driver version of every
  graphics adapter and the graphics timeout settings.
- **Diagnostics:** The report has a text preview to check and edit before copying, with stronger masking. The crash card
  names the faulting module and its likely cause.
- **Diagnostics:** A clear message, listing every missing instruction set, when the processor lacks what the engine
  needs.

### Changed

- **Coroq:** The launcher is `Coroq.exe`, the command line tool `coroq-cli.exe`, and its MCP server is named `coroq`
  (`coroq-cli mcp --install <client>`). Environment variables start with `COROQ_`.
- **Import:** At first start, settings, library and saves left by Kelvaroq are copied to Coroq's folders. Shader
  Preparation runs once on every graphics card, and the pipeline cache is built anew.
- **Engine and performance:** Less processor time per frame, most of all in towns and interiors, and fewer waits between
  the processor and the graphics card. Game barriers are merged and batched, buffer views and textures are made ahead on
  worker threads, lookups take fewer locks, and logging runs on its own thread.
- **Engine and performance:** The lighting phase, the longest part of the frame in dense scenes, is split across two to
  four recording threads, and another render phase across two.
- **Engine and performance:** The graphics driver's background threads are left free by default, instead of held on two
  idle processors. The first session after a driver or engine update has far fewer long frames.
  `COROQ_DRIVER_BG_THREADS=low` brings back the old placement.
- **Engine and performance:** Thread priorities follow the frame: the game's frame thread and recording threads run
  above its job workers, and pipeline workers take the priority of the thread waiting for them. Game threads flush
  denormal numbers to zero, as the console does.
- **Engine and performance:** On Ryzen processors with two CCDs, the game runs on one, the V-Cache one on X3D models,
  and background work on the other. The CCD placement setting can also move Coroq's frame threads there, or turn this
  off. The processor cores setting gains Auto and No LP-E cores.
- **Engine and performance:** On PCs with 24 GB of memory or more, a lighter way to bind textures and buffers. Above 24
  GB, a faster memory allocator.
- **Engine and performance:** Frame rate limits are paced on fixed deadlines. With vsync and a limit at a whole fraction
  of the refresh rate, the matching sync interval is used.
- **Picture:** Defaults: DLSS in Quality mode; with no resolution chosen, the output follows the screen's height, at
  most 1440 lines; under Auto texture filtering, 16× where the game asks for anisotropic filtering.
- **Picture:** The intro movies are skipped by default, and the game starts at its loading screen.
- **Picture:** Game settings whose higher values break the picture are held: ray-traced sun shadows at Low; ray-traced
  local shadows, trees and thin-surface light at the game's own value; tree tessellation off.
- **Picture:** The HDR interface white goes from 80 to 500 nits, and it changes while the game runs.
- **Ray tracing:** Ray-traced lighting is calmer and less grainy indoors. Global illumination is held at High by
  default, because Ultra turns outdoor fog white, and the denoiser tuning is the game's own. Settings lift both.
- **Ray tracing:** Ray Reconstruction stays off by default. When turned on, it gets cleaner input: one mask for reactive
  and transparent surfaces, guides built off the game's thread, and reflection hit distances. It keeps the game's
  reflection denoising, and uses model E in the quality modes and F in the performance modes.
- **Ray tracing:** Ray tracing structures cost less to build, and reflections follow the global illumination tier for
  full or half resolution. On AMD cards, ray tracing waits about a second after a loading screen.
- **Upscaling and frame generation:** One rule decides the render size: the upscaler's mode or your scale, or with the
  upscaler off, the game's own size at your scale. Render scale now works with the upscaler off. The launcher and F10
  show the real render size, and scaled sizes sit on a 16-pixel grid.
- **Upscaling and frame generation:** DLSS uses DLAA from 98 % of the output. With no preset chosen, the model is K up
  to Balanced, M in Performance and L in Ultra Performance; RTX 20 and 30 cards keep K. Super Resolution no longer takes
  the game's reactive mask, so lights, glass and particles are steadier.
- **Upscaling and frame generation:** Frame generation smears less on fast turns: the motion of camera turns is
  repaired, and the game's camera turn limit is lifted. It pauses in game menus and while F10 is open. Motion blur is
  divided by the frame generation multiplier, and generated frames are paced more steadily.
- **Upscaling and frame generation:** Only the swap chain goes through Streamline, so frames cost less with frame
  generation off. XeSS frame generation starts on every brand of graphics card.
- **NVIDIA:** Shader Preparation fills the driver's own shader cache for the engine program the game runs, and waits for
  the driver's background compiles to finish, so the driver no longer compiles heavy pipelines again in play.
- **NVIDIA:** Smaller ray tracing structures. The driver profile gives every card a 2 GB shader heap.
- **NVIDIA:** Reflex: Off is fully off, its markers frame the real present, and its sleep pauses while the processor
  limits the frame rate.
- **NVIDIA:** RTX 20 and 30: the DLSS frame generation route stays unloaded when XeSS frame generation is chosen, and
  F10 says why.
- **AMD:** Compute shaders run in 32-lane waves where they allow it. A setting turns this off.
- **Intel:** Arc Alchemist gets lighter command lists. On Arc cards, Auto picks XeSS before FSR.
- **Memory and streaming:** Faster loading and streaming: game files go through the Windows file cache, decoded data
  stays in memory, and a faster zlib decoder is the default. Texture detail is unpacked on the graphics card, and
  logging and audio decoding cost less.
- **Memory and streaming:** Resizable BAR is used by default on PCs that have it. The engine writes graphics memory in
  place and keeps its tables in card memory, and its upload memory too on cards of 12 GB and more.
- **Memory and streaming:** Cards with 14 GB or more, in PCs with 24 GB of memory or more, may stream up to 12 GB of
  textures. When the game's streaming memory is full, it may borrow up to 2 GB more, and extra draw distance steps back
  until there is room.
- **Memory and streaming:** On PCs with 24 GB of memory or less, idle copies of graphics memory are released after a few
  seconds. Streamed memory is committed ahead on a background thread.
- **Memory and streaming:** 8 GB graphics cards are no longer held to 1080 lines, and use less memory for copies and
  constants. Cards under 10 GB reserve their video memory budget with Windows.
- **Shaders:** Faster translated shaders on every graphics card. Costly lighting and material work is skipped where no
  pixel needs it. Shaders the game needs first are compiled first, and Shader Preparation uses several processes.
- **Shaders:** Shader and pipeline caches are crash-safe pack files, and every entry is sealed: a damaged, cut or
  foreign entry is translated again.
- **Shaders:** Fewer pipeline hitches in play. Pipelines drawn in earlier sessions stay loaded while the card has room,
  pipelines made while the world loads are kept, and the fade-in variants of drawn pipelines are made ahead.
- **Game (saves):** Saves are written off the game's thread by default, and every way the game can end waits up to 5 s
  for them.
- **Game (controls):** The mouse picks one of the 8 weapon wheel slots, and the slot stays chosen on release. The
  vehicle camera's Auto return waits for the mouse to rest 3 s.
- **Game (audio):** Audio decoders run on the fast cores and wait on the sound already buffered. Opus audio decodes
  faster.
- **In-game menu:** The "Limited by" line is shown by default, and it names Shader Preparation when that holds the frame
  rate back.
- **In-game menu:** F9, F10 and notices are redesigned in blurred glass, with the launcher's palette, fonts and flat
  logo, in its light or dark theme. Rows show badges such as Next launch, Set by an environment variable, and
  Unavailable.
- **Launcher:** A new look: blurred glass in light and dark themes, new fonts, a flat logo, one icon set, and an amber
  Play button that stays readable on any cover. The window has its own frame with Snap Layouts, and glass dialogs
  replace the Windows message boxes in the launcher and Setup.
- **Launcher:** A new layout. The rail lists your games with their preparation state, then Add games, Warm-up, What's
  new, Help, Report an issue and Settings. The home page shows the featured game, the last session, shaders, saves and
  screenshots. Each game has a banner and Overview, Game settings, Saves, Mods and Tools tabs.
- **Launcher:** Settings has a side list (General, Storage, Updates, Hardware, Diagnostics, AI agents, About) and a
  search. Long lists show six rows and Show all, every page keeps its scroll position, and wheel scrolling is smooth.
- **Launcher:** Quieter pages: one status line under each game's title, the channel only in About, and fewer badges and
  icons. The stop card leads with Relaunch.
- **Launcher:** An animated mark on loading screens: the game's launch window, Shader Preparation, the launcher's
  loading states and Setup's progress. It stays still when Windows animations are off.
- **Launcher:** Presets show which one is in use and can be renamed. They keep this PC's monitor, audio device, HDR
  calibration, refresh rate and gamma, and Restore previous settings undoes a load. The PS5 Pro preset raises shadows
  and reflections, and the RTX 5090 profiles use high see-through shadows.
- **Launcher:** The game window's title bar follows the launcher's theme, and borderless full screen has square corners.
  The About page links to the community server.
- **Launcher:** System libraries load from System32 only, so a stray library beside the launcher is ignored.
- **Setup:** Coroq Setup and the installer are restyled in both themes. Texts say what is installed and that no game is
  included, with "Step N of 4" and Install, Update or Reinstall titles. The Journal and first-run setup use the
  launcher's look.
- **Command line and MCP:** AI agents and the MCP server are allowed by default, for new installs and for those that
  never chose. A player who turned them off stays off, each change still asks first, and `COROQ_MCP=0` closes
  everything.
- **Command line and MCP:** `--version` prints the version and the channel.
- **Benchmark:** The built-in benchmark runs as one module inside the game, and every run starts a new game: there is no
  save to choose. Routes: the main route, and an Atlantic road at night or by day and night; the five-zone route stays
  as a fallback. Expert options sit behind Advanced.
- **Diagnostics:** Log lines read the same everywhere: time, level, subject, then plain words. Engine messages say what
  is missing, then the fix.

### Removed

- **AMD:** The AMD frame rate fix batch file. The setting it changed is already off by default on every card.
- **Benchmark:** The separate script-hook bundle, its scenarios and the bundled save. The benchmark is built in.

### Fixed

- **Engine and performance:** A stop at start that happened about once in 22 launches.
- **Engine and performance:** Crashes and stops after about 10 minutes of busy play, when a game job is destroyed while
  queued, at the game's texture release check, when a worker pool runs empty, when the draw or tree record pool fills
  up, in the game's model check, on very large shaders, and when an older Visual C++ runtime loads first.
- **Engine and performance:** Page faults and lost devices: what the game retires while its command lists are still open
  now waits for those lists, abandoned lists are given up sooner, and freed view slots come back only once their lists
  finish.
- **Engine and performance:** The game recovers when storage or video memory refuses a request: command lists, heaps and
  texture memory are retried instead of ending the session.
- **Engine and performance:** The short hitch every five seconds while driving. Play no longer freezes for seconds when
  streamed memory is full, large batches of released objects no longer stall the present, and presenting generated
  frames no longer holds up the graphics queue.
- **Engine and performance:** Display driver faults on 8 and 10 GB cards when new pipelines were first bound from
  several threads at once.
- **Engine and performance:** A white screen with trainers. On hybrid laptops, the game no longer loses its swap chain
  at the first present.
- **Picture:** Black bars in the sky at dawn and dusk, blocks in sun shadows, squares in fog and indoors, blocks in
  light shafts, dark 8×8 tiles, coarse lighting squares, blocky lamp shadows, black skin, dark interiors and flickering
  distant windows.
- **Picture:** Backlit hair no longer glows, and smoke no longer blinks. Hair and beards no longer flash grey, fading
  characters no longer flash opaque, and skinned clothes no longer stretch.
- **Picture:** The dim picture at start with HDR. With HDR off, the game gets a proper SDR range.
- **Picture:** Car paint, roads and highlights no longer shimmer under an upscaler: the console's secondary texture bias
  is no longer passed. `COROQ_SECOND_LOD_BIAS=1` brings it back.
- **Picture:** Water: squares, stale color and red fringes at its edges, lost local light, and foam and ripples that
  dropped out or doubled.
- **Picture:** The dark speckled trail beside the player while turning, black blocks in fog at the edges of near
  objects, and bright patches and flickering points at Ultra global illumination.
- **Picture:** Missing shadow casters, lost draws and colored squares after about 10 minutes on 8 GB cards, stray
  geometry from unfilled indirect draws, and objects culled at the screen edge.
- **Picture:** Fire losing pixels and drawing long triangles on burning trees, fire and smoke volumes cut short, and
  corrupted facial animation.
- **Picture:** Black and miscolored surfaces with ray tracing off. No NaN or infinite value reaches the screen any more.
- **Picture:** Smeared cutscenes and black phone photos. Small text and thin lines no longer alias when the interface is
  larger than the window.
- **Picture:** Missing or stale textures after a streamed address is reused, from incomplete streamed reads, and in
  views over another format. One-tap point filtering is sharp again, and shadow filtering keeps the game's own.
- **Ray tracing:** Reflections: mixed reflections at 4K native and with DLAA, a dot grid on cars and metal at Ultra,
  dark lines every 8 pixels on paint, glass and water, water without reflections, NaN reflections, and black or stale
  tiles at native 4K.
- **Ray tracing:** Shadows and lighting: tinted tiles, dark blocks in foliage sun shadows, triangles missing from
  shadows and reflections, and the lower part of the picture losing global illumination with fine probes at large render
  sizes.
- **Ray tracing:** A crash on geometry without index data, and reads of freed structures after a rebuild.
- **Ray tracing:** With Ray Reconstruction on: ghost copies in the sky, flickering or perforated car windows, rain and
  particles, and grainy reflections.
- **Upscaling and frame generation:** A black band at the bottom or right edge with dynamic resolution. DLSS ignores bad
  input values, and its jitter cycle is long enough.
- **Upscaling and frame generation:** Frame generation comes back after Alt+Tab and after a stall. It no longer ghosts
  after a resolution or upscaler change, flickers for one frame or uses stale input. The HUD and subtitles no longer
  smear or flicker in generated frames, since the interface is passed apart.
- **Upscaling and frame generation:** Crashes in Streamline when NVIDIA's model cache cannot be read, and in FidelityFX
  after a device removal. FSR frame generation no longer keeps a processor core busy.
- **Upscaling and frame generation:** The first sharpened frame no longer hitches, CAS sharpening keeps HDR highlights,
  and an upscaler mode change no longer halves the texture pool.
- **Upscaling and frame generation:** Frame Warp's edge passes are built again, and Frame Warp works without the
  launcher.
- **NVIDIA:** Ray Reconstruction falls back to model E on drivers older than 580.00. At ×3 and ×4 frame generation on
  RTX 20 and 30, the Reflex sleep stays on, which avoids driver faults. NVAPI loads only from System32, and only on an
  NVIDIA adapter.
- **NVIDIA:** Bright areas and misplaced light cells in lighting and global illumination. With Ray Reconstruction on a
  card with little memory, Super Resolution is no longer made again right after it was let go.
- **AMD:** Hangs when entering the world on RX 7000 cards, and with seven older shaders on RX 7000 and RX 9000 cards.
  RDNA 4 effects are back.
- **AMD:** A crash at the first FSR frame on RX 6000 and RX 7000 cards: FSR 3.1 is now the default on every card but the
  Radeon RX 9000 series, which keeps FSR 4.
- **AMD:** A compiler crash or device loss at world entry on RX 9070 XT, 9060 XT and 7900 XT, and a device removal
  seconds later on RX 7000 and RX 9000.
- **AMD:** RX 6000 device faults in the world and with buffers past 4 GB. An RX 7600 hang on the first ray-traced
  frames, a hang at start from the breakable glass prepass outside RDNA 3, and an RDNA 4 driver hang in ray tracing.
- **AMD:** Lost sunlight on RX 7800 XT, black 16×16 blocks in sunlight, also on Intel, and a blown-out picture with FSR
  on some cards. Anti-Lag 2 no longer drops the frame rate when its driver wait hangs. The RX 7600M XT is treated as
  RDNA 3.
- **Intel:** Arc: glass and hair are drawn again, without green or magenta glass. No more random lit or dark 8×8 shadow
  tiles, Arc Alchemist's sun shadows keep their casters, and large shaders no longer stall the driver's compiler for
  minutes. Ray tracing shaders no longer hang.
- **Memory and streaming:** Stalls of up to half a second during streaming bursts, and of tens of milliseconds when
  reading large textures.
- **Memory and streaming:** 8 GB cards no longer crush textures after a brief dip. The map screen no longer loads
  forever on tight budgets, and video memory no longer keeps growing on long drives.
- **Memory and streaming:** Missing textures under low video memory, and a texture allocator failure that left streamed
  textures without memory. Storage reads refused near the memory limit are split and retried.
- **Memory and streaming:** A story cutscene that stopped the game when its streaming memory ran out. Other programs
  trimming their memory no longer trigger the pressure guard.
- **Shaders:** A shader that fails no longer ends the session. Damaged shader cache entries are rebuilt.
- **Shaders:** Pipelines the driver refuses twice are set aside instead of failing every Shader Preparation, and some
  pipelines are no longer prepared again at every start. Cards without double precision in shaders no longer refuse
  pipelines.
- **Shaders:** Under memory pressure, draws wait for their pipeline instead of being skipped, so objects no longer go
  missing.
- **Shaders:** GPU hangs and device removals: blinking particle emitters and hangs on 32-lane cards, a lane leaving
  before a group barrier, and fire lists that never ended.
- **Game (saves):** A damaged newest save no longer loses your saves: the last good version loads, and the damaged one
  is set aside.
- **Game (saves):** Saving checks free space first, and retries when an antivirus or cloud sync holds the file.
- **Game:** The weather no longer stays stuck when a script leaves it, and missions and presets keep their own.
- **Game:** The game starts without MicrosoftGame.config, with a warning. Mods load their libraries from their own
  folder first, and a faulty mod no longer drops the frame rate.
- **Game:** Photo mode returns its saved picture, HDR screenshots roll highlights off instead of clipping, and phone
  pictures are no longer skewed on screens that are not 16:9.
- **Game (audio):** On 5.1 outputs with back speakers, the side channels play on the back speakers. XMA decoding errors.
- **Game (controls):** Swapped mouse buttons in Windows are respected. The right mouse button no longer opens the weapon
  wheel in vehicles; Tab still does.
- **Game (controls):** The mouse comes back after an overlay such as Alt+Z takes it. A stick takes the map cursor back
  from the mouse, a key press takes map navigation back, and the map cursor stays on the map on 16:10 and taller
  screens. Short key presses survive hitches.
- **In-game menu:** The overlay no longer shows the upscaler as Off at times.
- **Launcher:** Play time counts on a steady clock, so sleep and clock changes no longer add to it. Settings changes are
  no longer lost when an antivirus holds the file.
- **Launcher:** Grey Windows caption buttons over the title bar, unreadable key caps in the light theme, and a literal
  "\n" in Polish and Chinese texts.
- **Setup:** A canceled setup no longer leaves files behind, and the language list has its panel again.
- **Diagnostics:** The device-removed report no longer blocks, and heap corruption is written to crashes.log. The
  Journal no longer cuts source names, and the crash card names the session's own error.

Known issues of this release are listed in the [release notes](launcher/RELEASE_NOTES.md#known-issues).
