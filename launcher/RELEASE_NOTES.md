# Indica 0.4.0 RC.1

Public prerelease - 30 December 2026 - based on Coroq 1.6.1 - frozen optimized engine from the internal 0.4.0 Alpha 1 preview

**Indica Classic 0.4.0 RC1** (package version `0.4.0-rc.1`, display version `0.4.0 RC.1`) is a **public prerelease** of Indica Classic on the complete Coroq 1.6.1 base (upstream 1.6.0 and 1.6.1). It is published as a GitHub prerelease and mirrored on GTAHub. **Indica 0.3.3 remains the current public stable release** (26 December 2026, Coroq 1.5.1), and the signed stable update feed still offers 0.3.3; no update feed carries RC1. This is a prerelease: **no stability or performance claim is made**, and upstream 1.6.x known problems and the limits below still apply.

Programs and installer carry no code certificate, so Windows SmartScreen or Smart App Control may warn. The original Indica branding and logo are retained in the launcher, installer and documentation.

## What’s New in Indica Classic 0.4.0 RC1

Compared with stable **Indica 0.3.3** on Coroq 1.5.1, RC1 moves to the complete **Coroq 1.6.1** base (including upstream 1.6.0 and 1.6.1) and finishes the RC work on F10 achievements, notifications, fresh-game timing and the embedded unlock chime.

### Indica Flow: one more real frame, not frame generation

- **What it is:** **Indica Flow** (upstream Coroq 1.6.0's "middle image") asks the game's own renderer to draw one more real frame between two of the game's frames. It is **not frame generation**: frame generation (DLSS, FSR or XeSS) creates frames between rendered ones from existing frames. Indica Flow can run on its own or, where supported, together with frame generation.
- **Where to find it:** in the launcher on the game's **Graphics** page under **Frame rate**, directly above **Frame generation**; in game in **F10 > Graphics**, also directly above **Frame generation**. The choices are **Auto** (default), **On** and **Off**. **Minimum game frames** (default 24) sets how many of the game's own frames it must leave. **F10** says why it is paused or unavailable and **F9** has an optional **Indica Flow in F9** row (off by default) that shows how many frames came from it.
- **What Auto does:** it turns on after the game shows its world when settings and memory allow, pauses where it would leave the game too few frames or the screen is already full, and rests in menus and while loading. **On** keeps it on except where it cannot run; **Off** stops it at once. It respects frame rate limits, V-Sync and the screen's refresh rate.
- **Costs and limits:** upstream measurements show Indica Flow helps most when the processor holds the game back; on the upstream test PC it used 1.1 to 1.3 GB more RAM, the game computes fewer of its own frames, and with a controller input can show up to about 15 ms later. With frame generation it is unfinished: the picture may stutter or controls may respond later; set **Indica Flow** to **Off** if so. It cannot show frames on a screen attached to another graphics card or on a virtual display; it does not work with DLSS frame generation on RTX 20 and 30 cards or with AMD FSR Ray Regeneration. Upstream 1.6.0 known problems include rare one-frame visual artifacts (icons, clothing, missing edge objects), extra view shake in fast mouse turns, and unresolved frame-generation/GPU-hang issues. Nothing here is a performance or stability promise; the full lists are in `CHANGELOG.md` and the shipped guides.

### Upstream 1.6.0 and 1.6.1 changes

**Graphics and picture**

- **HDR look** and **Color filter** (Off, 25%, 50%, 75% or 100%) in Display, in the launcher and F10; HDR highlights roll off softly on HDR screens that peak under 400 nits.
- **Ray Reconstruction reflections: Sharp** (off by default, next launch) with the optional **Reflection grain filter** under it; **Steadier bounced light** (off by default, next launch) reduces flicker in bounced lighting; **RCAS** sharpening is available for DLSS as well as FSR.
- **XeSS FG x3 and x4 (unofficial, off by default)** on supported NVIDIA and AMD cards; **Lighter DLSS (unofficial, off by default)** for RTX 20 and 30; **MFG Unlocker version** choice between 1.7.3 and 1.8.1; **16:10** aspect ratio; 80 FPS frame rate cap.
- Upstream 1.6.0 picture, lighting, reflection, shadow, shader and memory work, plus the 1.6.1 fixes: sky and ground squares with **Dark screen edges** off are fixed, and **Heat haze** off works again. The `COROQ_BY_HAND_SCREEN` workaround is no longer needed. Shaders are prepared once more at the first launch after updating, which can take several minutes (longer on a smaller processor).

**Controls, launcher and mods**

- New bindable **Focus** key (Caps Lock default) and **DLSS 5 on or off** key; expanded **DualSense** controls (light bar, player lights, wanted stars, haptic feedback, controller speaker, touchpad map, speed limiter on R2, trigger vibration); several are marked experimental or not yet tested on a physical controller.
- **Portable mode** in Settings > Shaders and storage keeps settings, saves, shaders, mods, logs and screenshots in Indica's own folder; **.asi** mods can be added on the Mods tab alongside `.dll` mods; simpler first-mod guide, mod checks through the command line and MCP, and a **Game Mode** shortcut on the This PC page.
- First-start **Image look** choice between **As on console** and **PC look** (PC look turns motion blur and vignette off by default); **F9 latency** display and **FPS only in simple view** option; a Live view on the Performance tab.
- **Key layouts:** Indica Classic keeps its two-choice **Indica** (default) and **Modern** layout in the launcher and F10; existing keys are preserved. Upstream 1.6.0's **PC standard** layout is not offered as a third choice in this Classic RC; existing PC layout files still parse for compatibility and show as **Custom**.
- **Fixes carried from upstream:** about 200 MB of memory retained per game on affected PCs without Resizable BAR is fixed; several freeze and crash causes are removed; settings rows that had no effect now act (including Water quality, Volumetrics quality, People texture limit and traffic/pedestrian density); save and audio fixes; and the 1.6.1 picture fixes above. These are upstream release notes, not new stability or performance claims.

### IndicaFX and CandyBody

- **IndicaFX (Powered by CandyFX)** remains in the launcher and F10: it grades the finished picture before frame generation, with switches for detail, light, colour, stability, sun shadows and frame-generation road detail, so it can be compared on and off in place.
- **CandyBody** remains per character (Lucia and Jason) with body-area adjustments and a reset to the game's own body.
- The former movement bridge and its external script loader are **not carried forward**: they are absent from the build, menus, settings rows, guides, notices and credits. No other Indica feature is silently removed: Indica and Modern key layouts, the six curated presets (Series S, Series X, PS5 Pro, Ultra, Ultrawide, Ultrawide Max), QoL add-ons, saves, backups, mods and launcher branding remain.

### F10 achievements, notifications and the embedded unlock chime

- **On by default for RC builds:** F10 achievements and achievement notifications are enabled by default. Explicit opt-out is still honored through the environment variable `COROQ_LAUNCHER_ACHIEVEMENTS=0` and the saved achievement and notice switches. No VBS launcher is required for the embedded launcher path.
- **Fresh-game timing fixed:** a genuine new game (no real save container in the active profile) seeds the achievements store and skips the 60-second quiet catch-up, so its first live 100% unlock is dated and noticed honestly. Existing saves, imported saves and unknown or unreadable save states keep the 60-second quiet sync; storage-only or settings-only data does not count as an existing save. Restarts keep the seeded state, and duplicate reports stay silent.
- **Embedded unlock chime:** after a confirmed live unlock, the launcher plays the embedded MP3 once asynchronously after the durable bridge acknowledgement. Achievement or notice opt-outs, quiet catch-up, stale sessions, duplicates and failed writes or acknowledgements stay silent. The visual notification is independent of the sound.
- **Sound timing:** the chime is played by the launcher after the engine reports the unlock, within about the 0.5-second bridge poll interval, and requires the launcher process to stay running; it is not an in-engine immediate sound.

### Retained features, external TrueKeys and download-only mods

- **Retained from 0.3.3:** Indica and Modern key layouts, the stock Game settings > Controls > Key layout slider, six curated presets, QoL improvements with QoL OFF meaning not loaded (disabled plugins parked outside `qol\live`), bundled QoL components, saves and backups, mods, launcher branding and the nine Classic languages.
- **TrueKeys is external:** Indica does not download, bundle or install TrueKeys. If TrueKeys is in the game's folder, Indica recognizes it on the next launch and **Keyboard and mouse handled by** defaults to **TrueKeys**; set it to **Indica** to use Indica's keyboard and mouse while TrueKeys stays on disk. TrueKeys is the only mod that belongs in the game's folder; it handles keyboard, mouse and button icons, while Indica keeps controllers, F9, F10 and graphics. If TrueKeys has not started within a minute, Indica takes keyboard and mouse back and says so in F10.
- **Download-only mods stay download-only:** **Leonida Motels 0.8.0** and **Homestead 0.4.1** are catalog entries, off by default and never bundled in the installer, package or payload. Turning one on asks first and downloads it from its official release. Homestead is not MIT: its licence allows personal play, backup copies and sharing links or screenshots only; do not mirror or redistribute it. The optional Christmas pack is excluded. Indica never seeds or edits Homestead settings; set **Settings > General > Controller shortcut > Off** manually to avoid the L3 + R3 (LS + RS) conflict with Indica's Caps Lock chord. Keep backups of Homestead saves; large vehicle collections or selling down are user-data risks.

### Known limitations and disclosures

- **Engine metadata:** the frozen optimized `coroq-engine.exe` (61,550,592 bytes, SHA-256 `74249e84e809ce2e06bd271b931583940d5175efd4e39e86c7115096c1384844`) and `coroq-watch.exe` (344,576 bytes, SHA-256 `c968d2b0c67703379e523ae1d5da49d6edb5bfdf46728b087b5f0a2e29c06768`) are preserved byte-for-byte from the internal 0.4.0 Alpha 1 preview. They keep internal `0.4.0-alpha.1` version metadata while the launcher, CLI and package report `0.4.0-rc.1` / `0.4.0 RC.1`. No new PGO profile or engine rebuild was made for RC1.
- **Unlock sound licence:** the unlock chime is a user-supplied 20,826-byte MP3 (SHA-256 `fc91ac82495869b191e70a3bf555f7f5b44ef63704da0bae4106414bb1f40bae`), included unchanged and embedded in `coroq-desktop.exe` as resource `indica-achievement-unlock.mp3` at the user's direction. **Its redistribution terms are unverified and no licence is claimed for it.** A future non-prerelease public release requires clearing redistribution rights or replacing it. Credits and third-party notices for everything else are in `NOTICE`, `THIRD_PARTY.md` and `licenses/`.
- **No live validation claimed:** verification for RC1 is offline and static plus synthetic self-tests. No live gameplay, game launch, live installer run, audible sound playback or update-feed validation is claimed; programs and installer carry no code certificate.
- **Upstream limits remain:** frame generation, ray tracing and Indica Flow limits, unverified AMD Radeon and Intel Arc paths, one-frame visual artifacts, startup hangs under investigation and other upstream known problems documented in `CHANGELOG.md` and the shipped guides remain. Indica 0.3.3 is still the stable release for normal play.
- **Source and packaging:** the package includes `native/source.zip` and the release page provides a matching source archive generated from the public release commit. The complete NVIDIA DLSS 5 NR runtime (`native/streamline/nvngx_dlssnr.dll`) is included in the published portable package as in 0.3.3.

### Install and update

**Stable, recommended for normal play - Indica 0.3.3 (26 December 2026, Coroq 1.5.1):**

1. Download [`IndicaSetup.exe`](https://github.com/PoeticInsanity/Indica/releases/download/v0.3.3/IndicaSetup.exe) or [`Indica-windows-x64.zip`](https://github.com/PoeticInsanity/Indica/releases/download/v0.3.3/Indica-windows-x64.zip) from the [stable 0.3.3 release](https://github.com/PoeticInsanity/Indica/releases/tag/v0.3.3) or its [GTAHub mirror](https://git.gtahub.st/PoeticInsanity/Indica/releases/tag/v0.3.3). Stable links, signed stable feed and `releases/latest` remain unchanged.
2. Run the installer or extract the portable archive into its own folder and start `Indica.exe`; add your game folder in the launcher, apply recommended settings and press Play.

**Try the prerelease - Indica Classic 0.4.0 RC1:**

1. Download [`IndicaSetup.exe`](https://github.com/PoeticInsanity/Indica/releases/download/v0.4.0-rc.1/IndicaSetup.exe) or [`Indica-windows-x64.zip`](https://github.com/PoeticInsanity/Indica/releases/download/v0.4.0-rc.1/Indica-windows-x64.zip) from the [RC1 prerelease](https://github.com/PoeticInsanity/Indica/releases/tag/v0.4.0-rc.1) or its [GTAHub mirror](https://git.gtahub.st/PoeticInsanity/Indica/releases/tag/v0.4.0-rc.1), and compare SHA-256 with `SHA256SUMS-release.txt`.
2. Run `IndicaSetup.exe`. It is unsigned: if SmartScreen appears choose **More info > Run anyway**; Windows 11 **Smart App Control** blocks unsigned programs and allows no exception. Or extract the whole portable archive (top folder `Indica-0.4.0-rc.1`) into its own folder and start `Indica.exe`.
3. RC1 is not offered through the signed stable update feed and no RC update feed is published for it. To return to stable, install 0.3.3 from its release page. Settings, saves, shader caches and mods live in `%APPDATA%\Indica` and `%LOCALAPPDATA%\Indica`; back them up before testing a prerelease. The first launch after updating prepares shaders once more.

---

# Indica 0.3.3

Stable release - 26 December 2026 - based on Coroq 1.5.1

Indica 0.3.3 is the current public **stable release**, released on 26 December 2026 on the complete Coroq 1.5.1 base. It
follows Indica 0.3.2, which remains available and is superseded by 0.3.3; 0.3.1 remains available and is superseded, and
0.3.0 remains the previous stable release. Release title is **Indica 0.3.3** only. The release is published on GitHub
Releases, mirrored on GTAHub, and offered through the signed stable update feed (`indica-update-stable` in Settings >
Updates). The engine is a **fresh-profile PGO build**: profile `engine/pgo/coroq.profdata`, 17,813,536 bytes, SHA-256
`1ec5af7148154a369948b2273bdd39bc6eb96987ce54aee656f25573dd863f04`, captured on two fresh routes (six-zone reference route:
9,417 functions; five-zone varied-weather route: 8,513 functions; 47,042 functions in coverage, 9,512 ran,
`error_count=0`), passed the strict gate with 0 functions without profile data, 0 mismatches, the documented
`COROQ_PGO_MAX_FUNCTION_KB=1280` override, freshness and size guards, exit 0. Optimized `coroq-engine.exe` is 50,143,232
bytes (47.8 MiB, `.text` 32.58 MiB, largest function 634.4 KiB), SHA-256
`8d035a4fec229a36f703ef191d9e441eda50fa32785007711bdbdd60df8f06e3`; `coroq-watch.exe` 233,984 bytes, SHA-256
`c46d8cfad89eb98ce571afb5449d31f512489e58396750850ba93fe51a8c9e41`; `PGO-REPORT.txt` 1,042 bytes, SHA-256
`b0842e8f9e4d5467ba4a10f0e2dedaf323f1398e41834b91b1754912a6936d90`. Earlier PGO records for the frozen T1905
upload-ready 0.3.3 candidate are that frozen candidate's history/evidence only, not this release. The complete 0.3.2
release notes below remain unchanged for history.

## In this release

- **Stable release (published; PGO-valid):** Indica 0.3.3 released 26 December 2026 on the complete Coroq 1.5.1 base;
  GitHub Releases, the GTAHub mirror and the signed stable update feed carry it; Indica 0.3.2 remains available and is
  superseded by 0.3.3.

- **Key layout slider (Indica / Modern):** the separate launcher **Settings > Controls** page and the redundant
  **Control preset** row are removed. The stock top **Game settings > Controls > Key layout** row is now a
  two-segment slider labelled **Indica** (default) and **Modern** in all nine languages, in the launcher and F10.
  **Indica** is the stock Coroq 1.5.1 **Action game** layout with only these shared and per-context changes:
  `[keys] Walk = "LAlt"`, `DpadDown = "Down, Z"`, `LS = "LShift, CapsLock"`, `RS = "C, CapsLock"`,
  `[on_foot] walk_scale = 0.4`, `[keys.vehicle] RB = "Mouse1, Q"`, `[keys.boat] RB = "Mouse1, Q"` and
  `[mouse] enabled = true`. **Modern** is the unmodified stock **Action game** defaults. Choosing either applies at
  once; **Custom** appears when the overlay matches neither. Caps Lock on LS and RS forms the L3 + R3 chord
  (slow-motion aim and on-foot scan); Q selects the next station on RB in vehicles and boats while Mouse1 remains;
  Z stays the second D-pad Down key while the stock Down arrow remains. No Sprint helper, no `sprint_mode` write, no
  A, X or B overrides and no other changes. A new installation uses Indica as its default without writing an overlay;
  existing users' overlays are not silently rewritten. Saved keybind profile data, backups/customizations and stock
  per-game/F10 editing remain; the per-device profile UI is not shown in this follow-up.
- **Sidebar cleanup:** removes only the bottom **Ultrawide** and **Ultrawide Max** shortcuts; presets, display
  controls, **Guide** and **Reset** remain.
- **Animated shader leaf:** the rail's missing flame glyph is replaced by the Indica leaf, cold (needs preparation),
  thawing with real progress (blue to purple to amber gentle pulse), paused/stopped frozen, and ready fiery
  orange/red tips. Tooltips and accessibility use truthful shader states and localized text, with no invented
  percentages; reduced motion is respected.
- **QoL OFF means not loaded:** disabled live plugins (Fair Races, Kerosene, Spotify Radio including `.asi`, config and
  data) are parked outside `qol\live` in `%LOCALAPPDATA%\Indica\qol\parked` and restored only when toggled ON, so
  `qol\live` contains only enabled plugin files. ViceHook and its adapter are exposed and loaded only when an enabled
  live plugin needs them. Seed copy-if-absent and the enabled-row repair and reconciliation pass at startup and refresh
  handle only enabled rows and never re-seed or restore disabled plugin files into `qol\live`. Native mods (Leonida
  Motels, Homestead) and Discord presence run only when enabled, healthy and installed; download-on-toggle never
  downloads while OFF; `COROQ_QOL_MODS` and `COROQ_LOAD_DLLS` include only enabled entries. The 0.3.2 QoL store
  migrates on the next normal launch or refresh; safe or no-mods launches leave the store untouched. Damaged or missing
  parked files fail closed, and backups and health state are preserved.
- **First-run graphics preset picker:** offers Indica's curated six presets: Series S, Series X, PS5 Pro, Ultra,
  Ultrawide and Ultrawide Max, matching Game settings and F10; skipping keeps Ultra for this PC.
- **Launcher taskbar identity fix:** on 0.3.2 the running launcher's taskbar button took the Grand Theft Auto VI game
  shortcut identity and icon because Windows associated `coroq-desktop.exe` with the game shortcut (the only shortcut
  targeting `coroq-desktop.exe` was the game shortcut with the VI icon). In 0.3.3 `coroq-desktop.exe` sets an explicit
  taskbar AppUserModelID (`PoeticInsanity.Indica.Launcher`) so its taskbar button and window show the Indica title and
  leaf icon, not the game shortcut identity. The GTA VI icon remains on the actual game window (`coroq-engine.exe`
  executable and window resource) and on GTA VI game shortcuts: desktop, Start menu and Steam shortcuts, embedded
  `game.ico` and the shortcut icon cache (`%APPDATA%\Indica\shortcuts`); existing installed game shortcuts and the
  cache keep the GTA VI game icon on update or launch. Only the Indica launcher's own identity stays the Indica leaf:
  `Indica.exe`, `coroq-desktop.exe` executable, window, tray and taskbar button, launcher shortcuts, `coroq-cli.exe`,
  `coroq-nvprofile.exe`, setup and uninstaller; no GTA VI icon is used for the launcher executable, executable icon,
  window, tray, taskbar button or launcher shortcuts, while the embedded `game.ico` remains only as the source for
  GTA VI game shortcut icons. Current 0.3.2 installs keep the old taskbar behavior until they update to 0.3.3.
- **Homestead 0.4.1 download-only catalog:** pinned default OFF, never bundled. Official GTAHub v0.4.1 asset
  `Homestead-0.4.1.zip` 95,700,570 bytes, SHA-256 `42a37d1b0aec6cae58681b01769cc501409c94f744cea33852c53e9142cac23d`;
  `homestead.dll` 39,335,424 bytes, SHA-256 `b5181b7a6acae0cbd8afed1ababd906c3ca4740442bf0e24900da1f988a0d1be`;
  `Homestead\` data 3,429 files / 55,833,948 bytes (~90.8 MiB extracted total). Non-MIT Homestead licence (personal play
  and sharing links only; `LICENSE.md` not inside the ZIP) with download-only notice; optional `Christmas-1.hsp` pack
  excluded. Generated user files, saves and preferences are preserved. Indica does not seed or edit Homestead
  preferences; set **Settings > General > Controller shortcut > Off** manually to avoid the L3 + R3 conflict with
  Indica's Caps Lock LS + RS chord. Existing preferences, records and disabled states stay untouched.
- **Retained:** the complete 0.3.2 base on Coroq 1.5.1, curated six graphics presets, QoL payload set and the
  documented 0.3.2 Option A PGO record as history.

## Release status

- **Published stable release:** Indica 0.3.3 is the current public stable release, released 26 December 2026 and published
  on GitHub Releases, mirrored on GTAHub, and offered through the signed stable update feed (`indica-update-stable` in
  Settings > Updates). It follows 0.3.2, which remains available and is superseded by 0.3.3; 0.3.1 remains available and
  is superseded, and 0.3.0 remains the previous stable release. Release title is **Indica 0.3.3** only. No live gameplay,
  installer or update-feed validation is claimed.
- **Fresh-profile PGO (valid):** the release engine is a fresh-profile PGO build from `engine/pgo/coroq.profdata`
  (17,813,536 bytes, SHA-256 `1ec5af7148154a369948b2273bdd39bc6eb96987ce54aee656f25573dd863f04`, 47,042 functions,
  9,512 ran, `error_count=0`). The strict gate passed: 0 functions without profile data (limit 0), 0 mismatches (limit
  0), documented `COROQ_PGO_MAX_FUNCTION_KB=1280` override, freshness passed, size guard passed, exit 0. Optimized
  `coroq-engine.exe` 50,143,232 bytes, SHA-256
  `8d035a4fec229a36f703ef191d9e441eda50fa32785007711bdbdd60df8f06e3`; `coroq-watch.exe` 233,984 bytes, SHA-256
  `c46d8cfad89eb98ce571afb5449d31f512489e58396750850ba93fe51a8c9e41`; `PGO-REPORT.txt` 1,042 bytes, SHA-256
  `b0842e8f9e4d5467ba4a10f0e2dedaf323f1398e41834b91b1754912a6936d90`. The frozen T1905 upload-ready 0.3.3 candidate PGO
  record in `docs/releases.md#pgo-evaluation-033` is that frozen candidate's history/evidence only, not this release.
- **Checks and unsigned/live-validation limits:** Homestead suites passed 10/10 (133.15s) and QoL payload tests passed
  14/14; new launcher binaries are `coroq-desktop.exe` 12,813,824 bytes, SHA-256
  `0f0db08e0c991bf45b953096fe070d7b6a9226b6ac9b20b6a1bd14cde7ef6fae` and `coroq-nvprofile.exe` 131,584 bytes, SHA-256
  `ded9fbe741950c2fa123c402dd7741f784231c9c90caceaf72c51fe019b577bf`. Indica programs and the installer remain
  unsigned, with SmartScreen and Windows 11 Smart App Control limits disclosed. Live in-game validation of ViceHook
  0.33.0 and its adapter, Fair Races, Kerosene, Spotify Radio, Leonida Motels, Homestead 0.4.1, TrueKeys and ultrawide
  hardware remains a user-approved test window; no live gameplay, installer or update-feed validation is claimed for
  this release.

# Indica 0.3.2

Stable hotfix - 25 December 2026 - based on Coroq 1.5.1

Indica 0.3.2 is a hotfix on the complete Coroq 1.5.1 base that supersedes Indica 0.3.1, which was live briefly. It
keeps the complete 0.3.1 feature set and fixes the Keybind editor so presets and edits reach the selected game; the
Control preset is simplified to Indica Classic only. Release title is **Indica 0.3.2** only. The installer, uninstall
entry, About page, launcher rail, CLI and MCP server report `0.3.2` (Windows file version `0.3.2.0`), and the engine's
user-visible display and version resource are `0.3.2`; engine workspace and crate package metadata stay `0.3.1` solely
for PGO profile symbol compatibility (`engine/Cargo.toml` and `engine/Cargo.lock` are byte-identical to the 0.3.1
baseline), with the launcher, CLI, installer and setup at `0.3.2`. The full 0.3.1 notes and upstream Coroq 1.5.1
reference remain below.

## Fixed in 0.3.2

- **Keybind editor overlay path:** the editor now reads and writes the selected game's controls overlay at
  `games\<hash>\overlay.toml` (inside that game's own settings folder), so presets and edits reach the game; the root
  `overlay.toml` is used only when no game is selected.
- **Control preset simplified to Indica Classic only:** it uses Coroq's stock **Action game** bindings (Space and
  Enter jump and confirm, R is X, LShift is the stock LS binding) with **DpadDown = "Down, Z"** added: **Z** is a
  second D-pad Down key for the map and character wheel while the stock Down arrow remains (GTA V muscle memory). Its
  only other additions are **Walk** on **Left Alt** and 40% walk speed (`on_foot.walk_scale = 0.4`). It writes no
  custom A, X, LS or B overrides, no `[keys] Sprint` binding and no `on_foot.sprint_mode` change. Information only, no
  binding added: Red Dead Redemption 2 Dead Eye is **Caps Lock** on PC (**L3 + R3** while aiming on a controller);
  Indica does not add Caps Lock or slow motion to the preset.
- **Control preset selector:** the **Control preset** row is the original Coroq-style segmented pill slider with the
  single stop **Indica Classic**. Choosing the stop applies it immediately, the row shows **Custom** when the overlay
  does not match, and the **Current layout** hint remains. **My Keybinds** apply and save remain separate action rows,
  not another slider stop; the old separate Apply buttons are gone.

## Retained from 0.3.1

- **QoL Improvements and hidden manager:** launcher-only Settings > System fold with six rows (Fair Races, Kerosene,
  Spotify Radio, Discord presence, Leonida Motels, Homestead), all nine QoL add-on entries (ViceHook 0.33.0, ViceHook
  Kelvaroq adapter 0.33.0, Fair Races 0.4.1, Kerosene 0.14.1-alpha, opt-in Spotify Radio 0.3.3, optional
  download-on-toggle Leonida Motels 0.8.0 and Homestead 0.4.0 default OFF, parked Garage Homestead Add-on 0.6, and
  launcher-owned Discord presence with the built-in official app ID). Kerosene's seed keeps only F4, turns every other
  hotkey and pad binding off, and disables updates, Workshop and network access; QoL files never appear in Mods and
  downloads are accepted only from official pinned releases.
- **Visible Safety UI:** Settings > Safety persisted Safe launch toggle (default off; skips user mods, hooks and QoL
  add-ons while keeping lists; one-shot Play once without mods remains), Stock graphics repair for Shared and all
  games or one game with backups and confirmations, and Restore backup for one target or Shared and all games across
  shared and game homes with status and partial-failure reporting.
- **Six-preset lineup:** Series S, Series X, PS5 Pro (upstream Coroq 1.5.1-style native 1440p, DLAA, fixed 2x frame
  generation, 30 FPS cap, Series X console profile, native 16:9 with no display override, distinct from Ultrawide),
  Ultra (corrected defaults), Ultrawide and Ultrawide Max, with persistent history and hardware notes.
- **Keybind editor:** Settings > Controls editor with separate Keyboard and mouse and Controller sections, key and
  controller conflict detection including D-pad and pad labels, My Keybinds, per-device profiles in
  `%APPDATA%\Indica\keybinds\profiles.json`, save, apply and delete, reset, automatic keys backups and TrueKeys and
  KeysHeld locks; labels in all nine languages.
- **Other 0.3.1 work:** Coroq 1.5.1 TrueKeys, 16:10 output, frame-rate limit steps 75/90/144, Expand all sections;
  headless `--play` and GTA VI shortcut icon; Shader Prep; Quick Play; settings backups and rollback;
  performance-at-a-glance and ultrawide quick controls/preview; all nine approved QoL items are included.
- **Horn and headlights while driving:** G is the game's native horn key and H is the headlights key; on a
  controller, left-stick click is the horn and B is the lights. **Indica Classic** keeps the stock **Action game**
  binding with **LS** on **LShift**, so **Left Shift** also sounds the horn while driving; no extra binding is added
  beyond the game's native wheel controls.
- **PGO:** 0.3.2 reuses the unchanged 0.3.1 profile (17,768,608 bytes, SHA-256
  `64d1e3eff139d6fa2dea35e678e95555cd50b4d91c2464f99b6a43e2d3c38ba8`; recorded on frozen engine code `13e12842`,
  no recapture). Under Option A, engine workspace and crate package metadata stay `0.3.1` solely for PGO profile symbol
  compatibility (`engine/Cargo.toml` and `engine/Cargo.lock` byte-identical to the 0.3.1 baseline), while the engine's
  user-visible display and version resource are `0.3.2` (PE resource `0.3.2`); the launcher, CLI, installer and setup
  are `0.3.2`. The rebuild passed the existing-profile gate `COROQ_PGO_MAX_MISSING=0`, `COROQ_PGO_MAX_MISMATCH=0` and
  `COROQ_PGO_MAX_FUNCTION_KB=1280` (after the original default-1024 KiB refusal at 1066.2 KiB): 0 functions without
  profile data (limit 0), 0 mismatched (limit 0), freshness gate passed, `.text` 31.06 MiB -> 31.06 MiB (+0.0%)
  against the previous 0.3.1 engine, largest function 1066.2 KiB and size guard passed; build exit 0. Shipped 0.3.2
  binaries are new hashes: `coroq-engine.exe` 48,416,256 bytes, SHA-256
  `7c6429ce0bcda856b497e7e8a8509b6fc4995c06486cbe449d4d91fbcf5af01c`; `coroq-watch.exe` 233,984 bytes, SHA-256
  `33c34d8049e19024b0784c352a9d0fea7d48b21dc39bbbc777c9f52445994e58`; `PGO-REPORT.txt` 1,143 bytes, SHA-256
  `9d002815411fae2e69025bf2a7fae4e690aad7e23259ceebd87230c52ca08f0e`. No live manual in-game benchmark was run for
  0.3.2; the complete 0.3.1 PGO record remains below unchanged.

## Known issues and limits

- **Unsigned packages:** Indica 0.3.2 programs and installer are not code-signed. Windows SmartScreen may ask for
  confirmation (**More info > Run anyway**), and Windows 11 Smart App Control blocks them with no exception.
- **Live validation pending:** packaging, hash, store, download-safety and UI tests cover the 0.3.1 base and the
  0.3.2 Keybind fixes, but no live in-game session was run for this release. Live compatibility of ViceHook 0.33.0 and
  its adapter, Fair Races 0.4.1, Kerosene 0.14.1-alpha, Spotify Radio 0.3.3, and the optional Leonida Motels and
  Homestead downloads remains a user-approved live test window. TrueKeys in-game behaviour, Ultrawide and Ultrawide
  Max on RTX 4090 hardware, and real AMD Radeon/Intel Arc hardware remain unvalidated as noted in the upstream base
  notes.
- **Upstream limits:** Coroq 1.5.1's known issues remain as listed in the historical upstream notes below.

# Indica 0.3.1

Stable release - 25 December 2026 - based on Coroq 1.5.1

Indica 0.3.1 moves Indica to the complete Coroq 1.5.1 base and adds Indica's QoL release: the bundled and
download-on-toggle QoL add-ons, Discord presence, headless `--play` and GTA VI game shortcuts, the curated
six-preset lineup with PS5 Pro, Ultrawide Max and persistent preset history, Shader Prep, Quick Play, settings backups and
rollback, a dedicated Keybind editor, visible Safe launch and Stock graphics repair/restore UI, and the performance
and ultrawide overview panels. Coroq 1.5.1's TrueKeys support, 16:10 output, extra
frame-rate limit steps and other changes are retained. The upstream Coroq 1.5.1 notes are preserved below as a
historical reference; Indica uses its own curated preset lineup. The installer, uninstall entry, About page, launcher
rail, CLI and MCP server report `0.3.1` (Windows file version `0.3.1.0`).

## Indica in this release

### Approved QoL items: all nine included

All nine approved QoL items are included in 0.3.1; no approved item is excluded. God rays, old diagnostics and render
changes remain deferred to separate later review.

| # | Approved QoL item | Included in 0.3.1 |
| --- | --- | --- |
| 1 | Unified add-on manager and QoL Improvements group | Yes. Hidden add-on store and launcher-only Settings > System QoL Improvements fold (six rows) for bundled and download-on-toggle add-ons. |
| 2 | Preset library and history | Yes. Saved presets with hardware notes, up to 20-step persistent Undo per game across restarts, curated six-preset lineup (Series S, Series X, PS5 Pro, Ultra, Ultrawide, Ultrawide Max) and one-click Ultrawide action. |
| 3 | Shader Prep screen | Yes. Dedicated Shader Prep page with live ready, prepared, preparing and queued counts, Prepare all and Pause actions, and per-game cards with progress, log and intensity controls. |
| 4 | Safe launch modes and Stock graphics repair UI | Yes. Visible Settings > Safety page: persisted Safe launch toggle (default off; skips user mods, hooks and QoL add-ons, keeps lists), Stock graphics repair for shared and all games or one game with backups and confirmations, and Restore backup for one target or Shared and all games across shared and game homes with status and partial-failure reporting. |
| 5 | Settings, keybind and plugin backups and rollback | Yes. Automatic and manual settings snapshots with SHA-256 manifest, newest 12 kept, atomic rollback with pre-restore backup; automatic keys backups; covers launcher settings, per-game graphics and overlay, saved presets and small hidden QoL and plugin configuration. |
| 6 | Keybind editor | Yes. Dedicated editor under Settings > Controls with keyboard and mouse and controller sections, key and controller conflict detection (including D-pad and pad labels), My Keybinds, single Indica Classic and Indica Modern preset mechanism with separate Apply Indica Classic and Apply Indica Modern actions and hints that they set Walk on Left Alt (40% walk speed) and the sprint mode (holda for Classic, tap for Modern), Current layout reflecting Classic, Modern or Custom, the visible Walk row refreshing to Left Alt, per-device profiles in `%APPDATA%\Indica\keybinds\profiles.json`, save, apply and delete, reset, automatic keys backups and TrueKeys and KeysHeld locks. |
| 7 | Ultrawide quick controls and preview | Yes. Display page 32:9 quick panel and Indica-drawn preview of the 16:9 safe area, HUD placement, image fit and cutscene bars; writes backed up first. |
| 8 | Performance panel | Yes. Performance-at-a-glance summary (frame generation state, multiplier, generator, route, VRAM budget, estimate and peak) above every Performance view plus the F9 overlay. |
| 9 | Steam and Quick Play improvements | Yes. Steam shortcuts launch with `--play` and the GTA VI icon; Quick Play Continue last save and New game with an isolated profile under Local Indica quickplay. |

### QoL Improvements: all nine items

| Item | Status in 0.3.1 |
| --- | --- |
| **ViceHook 0.33.0** | Bundled, ON. `ViceHook.dll` with seed `ViceHook.ini` (console and reload keys none, update check off); license in `qol/licenses/`. |
| **ViceHook Kelvaroq adapter 0.33.0** | Bundled, ON with ViceHook. Signed loader `ViceHookKelvaroq.dll`; license in `qol/licenses/`. |
| **Fair Races 0.4.1** | Bundled, ON. `FairRaces.asi` and seed `FairRaces.ini`; Scroll Lock opens its panel; MIT notice included. |
| **Kerosene 0.14.1-alpha** | Bundled, ON. `Kerosene.asi` and `Kerosene/` data folder; seed settings enable only the F4 menu key, turn every other hotkey and pad binding off, and keep updates, Workshop and network access off; its bundled ViceHook 0.27.0, XInput proxy, SDL3 and updater scripts are excluded. |
| **Spotify Radio 0.3.3** | Bundled, OFF (opt-in). `vi_radio.asi` and seed `vi_radio.toml` with automatic updates off; needs the player's own Spotify setup; MIT notice included. |
| **Leonida Motels 0.8.0** | Download-on-toggle, default OFF, not bundled. sjackp's official release only; `Motels.dll` plus a `Motels.ini` sidecar in the hidden native store; all rights reserved. |
| **Homestead 0.4.0** | Download-on-toggle, default OFF, not bundled. svnvs's official GTAHub release only; `homestead.dll` plus `Homestead/` (3,428 files) in the hidden native store; personal play and share-links license. |
| **Garage Homestead Add-on 0.6** | Parked, not included and not offered. No download entry: it requires a third-party script loader and runtime that Indica does not include. |
| **Discord presence** | Launcher-owned, default ON. Built-in official Grand Theft Auto VI Discord app ID `1445160676522856458`; official app gets the minimal `In game` status and session timer only and the activity is cleared when a game ends. |

The **QoL Improvements** fold sits on the launcher's per-game **Settings > System** page above DLC/add-ons and has six
rows: Fair Races, Kerosene, Spotify Radio, Discord presence, Leonida Motels and Homestead, in all nine languages. It is
launcher-only and is not shown in the in-game F10 overlay. The hidden add-on manager keeps bundled files in
`%LOCALAPPDATA%\Indica\qol\live` (seeded copy-if-absent, never overwriting user settings), state in `state.json`, and
optional native downloads in `%LOCALAPPDATA%\Indica\qol\native`. QoL files never appear in the Mods
tab, the launcher checks the bundled live files and native downloads against the pins in `qol/manifest.json`, and
changes apply at the next launch. Damaged or missing files are flagged; turning an off row on reuses verified files
or repairs a damaged install; a user mod or script hook with the same file name is reported as a conflict and blocks
that QoL row.

Turning Leonida Motels or Homestead on shows credit, license, download and installed size and the official release
URL, then asks before downloading. Only the exact pinned official release asset is accepted: archive size and
SHA-256 are checked, extraction rejects unsafe paths, symlinks, reparse points, oversized entries or file count
overruns, and the runtime DLL and data pins are verified before files are published atomically to the hidden native
store. Offline and other failures leave the previous install intact and clean temporary staging; turning a row off
keeps installed files. Neither Mods, Homestead nor the parked Garage add-on is ever bundled in the installer, release
tree, cache or payload. The bundled `qol/` folder (259 files including `qol/manifest.json`, with all upstream
license/notice texts in `qol/licenses/`) ships in the release tree, installer and update payload.

On the engine side, the launcher composes the hidden QoL live layer and passes native QoL mods separately through
`COROQ_QOL_MODS` (basenames only, restricted to the hidden native store, separate from user `COROQ_MODS`); missing or
invalid entries are logged without failing startup, duplicates and conflicts with user hooks are refused, and load
order stays user mods, QoL native mods, then host callbacks. QoL rows that clash with a user hook name are suppressed
from the live layer while their warning stays visible.

### Coroq 1.5.1 base

Indica 0.3.1 includes the complete Coroq 1.5.1 engine, launcher, runtime, docs and upstream fixes on top of Indica's
identity and QoL work. Retained 1.5.1 features include **TrueKeys** keyboard and mouse support (Controls >
**Keyboard and mouse handled by**, offering TrueKeys or Indica), 16:10 output that fills the screen, frame-rate limit
steps 75, 90 and 144 FPS, the **Expand all sections** switch, the under-10-GB VRAM warning with **Switch to Series S**,
and the upstream engine and launcher performance work described in the historical notes below. Indica's curated
six-preset lineup (Series S, Series X, PS5 Pro, Ultra, Ultrawide, Ultrawide Max) replaces the upstream preset list;
the upstream "FPS first" and RTX 5090 presets are not offered.

### Presets, PS5 Pro, Ultra and Ultrawide Max

- **Curated six-preset lineup:** **Series S**, **Series X**, **PS5 Pro**, **Ultra** (marked **for this PC** and the
  default for new games), **Ultrawide** and **Ultrawide Max**, in that order. All six built-in presets cap the frame
  rate at 30 FPS. Series S and Series X request their console profile and leave console values to the game; PS5 Pro,
  Ultra, Ultrawide and Ultrawide Max use the approved 60 Hz title rate. Ultrawide and Ultrawide Max are offered with
  Series X and stay visible, dimmed with guidance, on Series S.
- **PS5 Pro:** the upstream Coroq 1.5.1-style native 1440p preset with DLAA, fixed 2x frame generation, a 30 FPS cap
  and the Series X console profile. It applies no display override (native 16:9) and stays distinct from Ultrawide,
  which remains the 32:9 preset.
- **Ultra corrected defaults:** the approved corrected effective-level tuning (DLSS Quality, fixed 2x frame
  generation, Ray Reconstruction with raw reflections and shadows, full reflections, 16x anisotropy, full textures,
  30 FPS cap, 2560x1440 borderless, accurate effective title levels and no-op options at maximum). Setup and VRAM
  guidance now name Ultra/Series S correctly instead of the removed Performance preset.
- **Ultrawide Max:** the corrected Ultra profile on a 32:9 borderless 5120x1440 display (title resolution 2560x1440),
  with the same 2x frame generation and 30 FPS cap. It warns on non-32:9 screens that the picture is fitted with bars
  while still rendering at 5120x1440. Hardware validation remains pending.
- **Preset library and history:** Undo now walks back through up to 20 preset changes per game across launcher
  restarts (settings, console and shader state), as long as `graphics.json` was not edited by hand. Saved presets can
  carry a cleaned hardware note (GPU, VRAM, screen) that exports and imports with the preset and appears in the
  picker. A contract-driven one-click Ultrawide action appears beside the game settings pages, with the 32:9 warning
  when needed.

### Headless --play, shortcuts and the other 0.3.1 additions

- **Headless `--play`:** `--play <game>` runs without a launcher window or tray icon. It adds the game to the
  library if needed, applies the same question-free launch preparation as the launcher (settings, user mods, script
  hooks, safe modes, save snapshots), runs through the same session handling, follows restart requests, returns the
  engine exit code, clears any pending windowed Quick Play profile, and exposes presence start/end hooks for Discord
  presence.
- **GTA VI game shortcuts:** desktop, Start menu and Steam shortcuts for a game use the published 76,630-byte GTA VI
  game icon; the launcher, setup and uninstall entry keep the Indica leaf icon.
- **Discord presence details:** new installs default ON; existing 0.3.0 settings mirror their previous privacy switch.
  The built-in official app ID is used unless a valid 17-20 digit custom ID is set on this PC
  (`INDICA_DISCORD_APP_ID` or saved preference); the official app receives only the minimal `In game` status and
  session timer. Custom apps may additionally show the optional game title/state and Indica assets. Turning the
  switch off stops Discord entirely and sends nothing; `COROQ_DISCORD_GAME` remains available to disable game
  presence separately.
- **Shader Prep:** a dedicated Shader Prep page shows ready games, prepared shaders, preparing/queued counts and an
  aggregate progress bar, with Prepare all and Pause actions and per-game cards that reuse the shader pane, live
  progress, log and intensity controls.
- **Quick Play:** the game Overview pane and Play menu offer **Continue last save** and **New game**. New game starts
  with a fresh isolated data profile under `%LOCALAPPDATA%\Indica\quickplay`, keeps the newest five per game, refuses
  unsafe keys and applies the fresh profile only to that launch's effective preferences; the player's saves and
  profile are never modified. It waits for shader preparation and clears the pending profile when a confirmation or
  other launch is cancelled.
- **Settings backups and rollback:** automatic snapshots before preset changes/undo and key or pad edits, plus manual
  **Back up now**, **Roll back** and a backup picker in Settings > General > **Settings backups**. Snapshots are
  zipped under `%APPDATA%\Indica\settings-backups` with a SHA-256 manifest, retain the newest 12, include launcher
  settings, per-game `graphics.json`/`overlay.toml`, saved presets and small text configuration from the hidden QoL
  store and mods, and never include saves, caches or payload binaries. Rollback validates the manifest, writes a
  pre-restore snapshot first and restores atomically.
- **Keybind editor:** a dedicated editor in Settings > **Controls** has separate **Keyboard and mouse** and
  **Controller** sections. It captures keys, mouse buttons and wheel for keyboard bindings and controller buttons by
  action and detects conflicts for keys and controller buttons (including D-pad and pad labels). It uses one preset
  mechanism — **Indica Classic** and **Indica Modern** — with distinct **Apply Indica Classic** and **Apply Indica
  Modern** actions and clear hints that they set **Walk** to **Left Alt** (40% walk speed) and the sprint mode
  (`holda` for Classic, `tap` for Modern); **Current layout** reflects Classic, Modern or Custom and the visible
  **Walk** row refreshes to **Left Alt**. It also offers **My Keybinds**. Keyboard and mouse and controller profiles are stored per
  device in `%APPDATA%\Indica\keybinds\profiles.json` (this device only); profiles can be saved, applied and deleted,
  bindings reset to defaults, and edits take an automatic keys backup. Capture is locked while a key or stick is held
  or TrueKeys owns keyboard and mouse. Labels are translated in all nine languages.
- **Performance at a glance:** every Performance tab view now sits below a summary panel showing frame generation
  state, multiplier and active generator, the active frame-generation route (direct NGX with pixel-scale or legacy
  normalized motion vectors, MFG Unlocker, unofficial RTX 20/30 DLSS route, FSR, XeSS or off), and the VRAM budget,
  estimate and last observed peak.
- **Ultrawide quick controls and preview:** the launcher's Display page starts with a 32:9 quick panel (32:9 or
  Screen aspect, HUD placement edges or centered, image fit bars or stretched, cutscene bars, and on-foot, vehicle
  and first-person FOV) and an Indica-drawn preview of the 16:9 safe area, HUD placement, image fit and cutscene
  bars. Writes are backed up first.
- **Safety UI — Safe launch and Stock graphics repair/restore:** Settings > **Safety** now exposes the persisted
  **Safe launch** toggle (default off). When on, every normal and headless launch skips user mods, script hooks and
  QoL add-ons while keeping the stored lists; the existing one-shot **Play once without mods** stays available. The
  same section provides **Stock graphics repair** for **Shared and all games** or one chosen game: it backs up each
  existing `graphics.json` beside the file (keeping five timestamped backups per target), writes clean stock
  defaults with the language preserved, and reports repaired file and backup counts. **Restore backup** restores the
  latest backup for one chosen target or for **Shared and all games** across shared and game homes, reports restored
  and failed counts on partial failure, and leaves each failed target's backup in place. Repair and restore ask for
  confirmation first and show status in the Safety section; labels are translated in all nine languages.

### Engine build and PGO

- **PGO verified (size-limit override disclosed):** the shipped `engine/pgo/coroq.profdata` was recorded on the frozen
  final engine code `13e12842` (Coroq 1.5.1 base) with the automated six-zone primary and five-zone varied-weather
  benchmark routes; both completed with zero route errors. Equal-weight merge: 17,768,608 bytes, SHA-256
  `64d1e3eff139d6fa2dea35e678e95555cd50b4d91c2464f99b6a43e2d3c38ba8`, 47035 functions, 7366 covered during training.
  This same profile was reused unchanged across the PS5 Pro contract/test-only rebuild (no recapture). The original
  capture gates passed; the default 1024 KiB single-function limit refused the build at 1066.2 KiB
  (`coroq_gpu::submission::draw::State::bind_all`), accepted with the documented `COROQ_PGO_MAX_FUNCTION_KB=1280`
  override. The final existing-profile rebuild ran upstream `engine/pgo/build.sh` with `COROQ_PGO_MAX_MISSING=0`,
  `COROQ_PGO_MAX_MISMATCH=0` and `COROQ_PGO_MAX_FUNCTION_KB=1280`: `PGO-REPORT.txt` (1,152 bytes, SHA-256
  `28acd2cbff85e95062d09751494da9d3410f9abdacb74f1286689b854ea742c0`) records 0 functions without profile data
  (limit 0), 0 mismatched (limit 0), freshness gate passed, `.text` 31.06 MiB to 31.06 MiB (+0.0%) against the previous
  build, largest function 1066.2 KiB and size guard passed (no function over 1280 KiB). Final engine 48,416,256 bytes,
  SHA-256 `9cb0e3fb5201097d69b3c0238d8d50f0abbfe2c29ac510e660d85b3af3758050`; watch 233,984 bytes, SHA-256
  `227064aa51130da046341a50d27d92285df7ac9a7ddafba7be6628010ded2bea`. Details are in `docs/releases.md` in the
  source repository.

## Known issues and limits

- **Unsigned packages:** Indica 0.3.1 programs and installer are not code-signed. Windows SmartScreen may ask for
  confirmation (**More info > Run anyway**), and Windows 11 Smart App Control blocks them with no exception.
- **Live validation pending:** packaging, hash, store, download-safety and UI tests cover the QoL work, but no live
  in-game session was run for this release. Live compatibility of ViceHook 0.33.0 and its adapter, Fair Races 0.4.1,
  Kerosene 0.14.1-alpha, Spotify Radio 0.3.3, and the optional Leonida Motels and Homestead downloads remains a
  user-approved live test window. TrueKeys in-game behaviour, Ultrawide and Ultrawide Max on RTX 4090 hardware, and
  real AMD Radeon/Intel Arc hardware remain unvalidated as noted in the upstream base notes.
- **Upstream limits:** Coroq 1.5.1's known issues remain as listed in the historical upstream notes below (including
  the 10 GB RTX 3080 issue and the rare >60 FPS audio-engine crash).

# Upstream base: Coroq 1.5.1

Stable channel · 25 December 2026

## New

- New "FPS first" preset in the launcher and F10: more FPS with no generated frames, but a less sharp picture, no ray tracing (except on cards with less than 7 GB), less traffic, fewer pedestrians and a shorter draw distance. With an RTX 5080 on our 16-core PC, even with upscaling off: from 67 to 85 FPS in the city, from 65 to 77 on the highway.
- 8 GB cards: "FPS first" gives about 15% more FPS than the default settings of 1.5.0, in the city and on the highway alike (measured with DLSS on a simulated 8 GB card; on a real one, the gain may be different).
- Coroq now works with TrueKeys, a separate keyboard and mouse mod: install it in the game's folder and play. In the launcher and in F10, "Keyboard and mouse handled by", at the top of Controls, lets you choose between TrueKeys and Coroq from the next launch.
- 16:10 screens (2560 × 1600, 1920 × 1200 and so on): the picture now fills the whole screen, with no black bars, and you see more at the top and bottom. That is 11% more pixels, so FPS can be a little lower. If you had picked a resolution, reset it to default to get 16:10. To go back to the old picture, set "Aspect ratio" to 16:9.
- "Frame rate limit" now also offers 75, 90 and 144 FPS, in the launcher and in the in-game menu (F10). Before, the list jumped from 60 to 120.
- Graphics cards with less than 10 GB of VRAM: the launcher now tells you when Series X needs more than the card has. One click on "Switch to Series S" and the game runs smoother. The launcher's VRAM estimate, too low on these cards, is corrected too.
- New "Expand all sections" switch in the launcher (Settings › General), off by default. When it is on, every section of a game's settings is open from the start. In F10 too, from the game's next launch.

## Changed

- Nothing to prepare again: your shaders from 1.5.0 still work.
- With "Frame rate limit" and frames generated by DLSS or FSR, the game now responds to your controls up to 50 ms sooner, with just as many FPS (measured on an RTX 5080, DLSS ×2, limit at 60 FPS).
- PCs without Resizable BAR (for example with a GeForce GTX 10, GTX 16 or RTX 20), or on Windows 10 or Windows 11 before 24H2: the graphics card now reads object data itself, so the CPU no longer has to copy it. Each frame takes 0.6 to 1.5 ms less (measured with an RTX 5080 on our PC limited to 6 cores, simulating both cases).
- GeForce RTX and GTX 16 cards: less work for the graphics card, same picture. Eleven of the game's calculations (lighting, sky, reflections, sun shadows, working out what is in view) now have an optimized version. Measured on an RTX 5080, at native 1440p with ray tracing: 0.55 to 0.7 ms less GPU time per frame. Not measured on less powerful cards yet.
- CPUs with 8 cores, when ray tracing is on: about 2 more FPS than with 1.5.0, in the city and on the highway alike (measured with an RTX 5080 on our PC limited to 8 cores).
- With ray tracing off, the game no longer prepares the scene for it: with 6 cores, each frame takes about half a millisecond less (measured with an RTX 5080 on our PC limited to 6 cores). The "FPS first" preset benefits too.
- CPUs with up to 6 cores: when you drive fast, the game waits less for the files it needs and textures arrive more steadily, because Coroq now reads files in the order the game asks for them (measured on our PC limited to 6 cores).
- Coroq now sends about half as much data to the graphics card for each frame (measured on an RTX 5080 with Resizable BAR). The saving is smaller without Resizable BAR or with less than 8 GB of VRAM.
- GeForce RTX cards: the game now starts about 1.5 seconds faster, because DLSS starts alongside it (measured on an RTX 5080). Exceptions: RTX 40 cards, DLSS frame generation on RTX 20 and 30 cards, frame generation with upscaling off, and the first launch after an update.
- Frame Warp: the freeze when you turn it on in F10 is now about a fifth as long, 50 ms instead of 260 (measured in game with an RTX 5080).
- RTX 5090 presets: the game's first load should now be shorter. "Shader compiler threads", which they set to 4, no longer slows down loading: it only counts while you play.
- The game's page now says "Ready to play" while the remaining shaders compile: no need to wait for the end. If you play, the rest compiles after your session.

## Fixed

- First session after shader preparation: the game could freeze for 1 to 5 seconds about ten times in the first minute (measured on an RTX 5080), because shaders that were ready waited for other, unrelated ones to compile. The cause is fixed: in our test session, the longest pause lasted a tenth of a second.
- World shown farther than on consoles, as with the RTX 5090 presets: the frame rate no longer collapses once VRAM is full. Coroq shortens the extra distance step by step, never below the console's, and restores it when there is room.
- Cards whose VRAM is full: F10 no longer advises setting "Texture detail" to "Full" when a lower level is already chosen. That would only have filled the card further.
- CPUs with 6 cores: in 1.5.0, some textures could stay blurry when you drove fast. They load on time again (checked with an RTX 5080 on our PC limited to 6 cores). There are also about half as many small stutters on the highway. The trade-off: about 1 FPS less at high speed, because all the scenery is drawn again.
- GeForce cards with Reflex on, no FPS limit and frame generation off: after a loading screen, the game could sometimes lose 3 to 4 FPS for over a minute (measured on an RTX 5080). This should no longer happen.
- Intel Arc B cards with ray tracing: water, reflections and bounced light could appear as blurry squares. We fixed the likely cause, found in our code, but have no Arc B card to check it: if you have one, tell us whether the squares are gone.
- Intel Arc cards: some decals (details laid over walls, roads and objects) and some surfaces with see-through parts could be missing. They should show up now, but we have not checked this on a real Arc card yet.
- Intel Arc cards with 12 GB or less and ray tracing on: patches of color could appear on shiny floors, metal and glass. They should be gone now, but we have not checked this on a real Arc card yet.
- NVIDIA cards: when Windows has cleared its shader cache, the launcher now notices as soon as you open it, and prepares the shaders again in the background. Before, you only found out after clicking Play, and had to wait.
- Shader preparation: the estimated time left is now close to the actual time. Before, it could say 20 minutes when only 3 were left.
- Clicking Play while shaders are being prepared: the preparation now stops within about 3 seconds (measured on an RTX 5080). Before, one long shader could make you wait 20 seconds or more. Shaders already prepared are kept.
- Closing the launcher within seconds of ending a session: it could stay open, and you had to close it a second time. It now closes the first time.
- The performance panel (F9) now follows what you change in F10. With upscaling off and frame generation on, it no longer says "DLSS Quality": DLSS or FSR then only runs for frame generation, and the panel says so. A new FPS limit shows within a second.
- The language you choose in F10 is now kept when you restart the game from F10. Before, F10 went back to the previous language.
- Going back to the previous version: the launcher now also offers it when Coroq is in a OneDrive folder, waits when a program briefly locks a file, and names that file if it stays locked. It used to refuse, and could even delete the version it had kept.

## Known issues

- Updating from 1.4.2 or older: if the launcher keeps saying "Its files are not online yet", download CoroqSetup.exe from git.gtahub.st (coroq project, Releases page) and run it. It installs the new version and keeps your saves and settings.
- 10 GB cards such as the RTX 3080, at 4K with DLSS Quality and ray tracing: after you close the pause menu, the game may drop to a few FPS until you restart it. For now, try DLSS Performance or a lower resolution. We are working on it.
- Above about 60 FPS, the game can crash, very rarely, because of a flaw in its own audio engine that does not show on consoles at 30 FPS. All versions of Coroq are affected. We have found the cause and are working on the fix.
- Not tested on a real card yet: what this version changes for Radeon and Intel Arc. If you have one of these cards, tell us how it runs. TrueKeys has not been tried in the game with this version yet either.

# Indica 0.3.0

Stable release — 24 December 2026 — based on Coroq 1.5.0

Indica 0.3.0 is the first stable release: the complete Coroq 1.5.0 engine and launcher with Indica's identity, four-preset
lineup, control presets and isolated data folders, plus the Purple Haze overlay restoration, the GTA VI game icon, OpenCode
MCP support complete NVIDIA DLSS 5 Neural Rendering runtime and the final-engine PGO profile.

> **Release amendment (packaging completeness):** the 0.3.0 packages were re-assembled to include the complete pinned
> NVIDIA DLSS 5 Neural Rendering runtime (`native/streamline/nvngx_dlssnr.dll`, 266,424,944 bytes, SHA-256
> `2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f`). Earlier 0.3.0 archives lacked this external
> runtime file; the engine binaries and the PGO profile are unchanged.

## Indica in this release

- **Data folders:** Indica uses `%APPDATA%\Indica` and `%LOCALAPPDATA%\Indica`. Existing Coroq, Kelvaroq or VODKA data is
  left untouched and is never imported, changed or deleted automatically; Indica data already in its own folders stays in
  place. No migration is required; to move settings or saves from Coroq yourself, follow the manual migration guide
  (`docs/manual-migration.md`).
- **Four built-in presets:** Series S, Series X, Ultra and Ultrawide, with Ultra as the default for this PC and Ultrawide
  locked to 5120×1440 32:9 borderless. Performance and RTX 5090 are no longer offered; saved settings that named them fall
  back to the starting preset for the PC.
- **Control presets:** Indica Classic and Indica Modern both bind Walk to Left Alt and set Walk speed to 40%; presets are
  opt-in and fresh installs keep stock controls. Coroq 1.5.0's Accelerate key, key ramps, per-context controller buttons
  and unrelated settings and keys remain preserved and editable.
- **Naming and attribution:** product identity, windows, folders, shortcuts, setup, repair and updates use the Indica name.
  Upstream Coroq 1.5.0 attribution, copyright and GPL notices are preserved; the game icon uses the GTA VI logo supplied
  for the game while the launcher, setup and uninstall entry keep the Indica leaf.
- **Complete NVIDIA DLSS 5 runtime:** the release includes the complete pinned NVIDIA DLSS 5 Neural Rendering runtime
  (`native/streamline/nvngx_dlssnr.dll`, 266,424,944 bytes, SHA-256
  `2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f`) with the other Streamline modules, so DLSS 5
  Neural Rendering is available when the game and graphics card support it.
- **Build note:** the engine uses a profile recorded on the frozen final Indica 0.3.0 engine by the two automated
  benchmark routes and verified with the upstream `build.sh` gates (0 functions without profile data, 0 mismatched,
  size guard passed); the merged profile is 17,195,824 bytes and covers 7,234 functions during training. Details are in
  `docs/releases.md`. No live manual in-game benchmark was run for this release.

## New

- OpenCode is now a supported MCP client: connect it from Settings › AI agents or add Indica under `mcp.servers` in its
  global `opencode.json`; the configuration reloads live.
- The game window, taskbar, Alt-Tab and splash-window icons now use the GTA VI logo supplied for the game. The launcher,
  setup and uninstall entry keep the Indica leaf.
- A stable build now uses the stable update channel by default and accepts only the official Indica stable feed; an explicit
  RC choice is preserved.

## Changed

- The F9/F10 performance overlay, the shader preparation indicator and the F10 inline FPS graph use the Purple Haze palette
  again instead of the stock orange and cream; the glass panel tint and edges follow the Indica Purple Haze theme.
- The product version is stable `0.3.0` (display `0.3.0`, Windows file version `0.3.0.0`); the installer, uninstall entry,
  About page, launcher rail, MCP server and CLI report `0.3.0`.

## Fixed

- Restored the Purple Haze overlay inks in the F9/F10 performance panel, shader-preparation and loading signs, benchmark
  graphs and the F10 menu FPS mini-graph, including the bare graph dash.
- Replaced the stock orange C + flame icon embedded in the engine and watcher with the GTA VI game icon.

## Known issues

- Hardware still not validated on real cards: GeForce GTX 10 and Radeon RX 5000, the Radeon and Intel Arc changes, lower
  latency with frame generation on AMD and Intel, DLSS 5 on RTX 40 cards other than the RTX 4090, and the DLSS
  frame-generation fix on RTX 40. Tell us how it runs if you have one.
- Ultrawide preset: the 5120×1440 32:9 PS5 Pro-class profile still awaits RTX 4090 hardware validation.
- RC1 (`0.3.0 RC.1`) has its automatic updater off by design and cannot auto-update; moving from RC1 to 0.3.0 uses the
  release page or the in-place setup. The RC2 test build (`0.3.0-rc.2`) can move to 0.3.0 through the in-place setup or,
  once the stable feed is published, through the updater with the stable channel selected.
- OpenCode configuration install, update, uninstall and refusal paths were tested in isolation; connecting from a
  running OpenCode window (live handshake/window launch) was not executed for this release.
- The game icon's 20 px and 24 px entries keep four corner pixels with alpha 1-4 from Lanczos resizing; the other seven
  of nine sizes have fully clear corners. Accepted as non-blocking.

# Indica 0.3.0 RC.2

Second RC candidate · 24 December 2026 · based on Coroq 1.5.0

Indica 0.3.0 RC.2 is the complete Coroq 1.5.0 engine and launcher with Indica's identity, four-preset lineup, control presets
and isolated data folders. It replaces the earlier RC.1 candidate (based on Coroq 1.4.2).

## Indica in this candidate

- **Data folders:** Indica uses `%APPDATA%\Indica` and `%LOCALAPPDATA%\Indica`. Existing Coroq, Kelvaroq or VODKA data
  is left untouched and is never imported, changed or deleted automatically; Indica data already in its own folders
  stays in place. No migration is required; to move settings or saves from Coroq yourself, follow the manual migration
  guide (`docs/manual-migration.md`).
- **Four built-in presets:** Series S, Series X, Ultra and Ultrawide replace the earlier lineup. Ultra is the default
  for this PC: the tested 1440p profile with DLSS Quality, fixed 2× frame generation, Ray Reconstruction with raw
  reflections and shadows, full reflections, 16× anisotropy, full textures and the game's 30 FPS cap. Ultrawide is
  locked to 5120×1440 32:9 borderless, with the PS5 Pro-class base, DLSS Quality, fixed 2× frame generation and
  Ultra's raw ray-reconstruction and reflection settings (hardware validation on RTX 4090 pending). The Performance and
  RTX 5090 presets are no longer offered; saved settings that named them fall back to the starting preset for the PC.
- **Control presets:** Indica Classic (default) and Indica Modern both bind Walk to Left Alt (hold to walk
  slowly with the move keys) and set Walk speed to 40% (`on_foot.walk_scale = 0.4`), alongside the shared
  keyboard and mouse layout, prompts style and sprint mode (`holda` for Classic, `tap` for Modern). Presets
  are opt-in: nothing is written until you pick one, fresh installs keep the stock controls until then, and
  existing layout files that lack the Walk binding show Custom until you pick Classic or Modern again.
  Coroq 1.5.0's Accelerate key (gas and key ramps), per-context controller buttons for on foot, vehicles,
  boats and aircraft, and every unrelated setting and key are preserved and remain editable in Controls.
  The legacy VODKA-only RightStickMouse bind is absent and unsupported in 1.5.0; legacy Indica-only
  reference binds listed in the controls guide are not applied by the engine. With experimental Native
  keyboard and mouse enabled, Left Alt is also the 1.5.0 Pressure gauge default; it is off by default.
- **Naming and attribution:** product identity, windows, folders, shortcuts, setup, repair and updates use the Indica
  name. Upstream Coroq 1.5.0 attribution, copyright and GPL notices are preserved.
- **Build note:** the shipped upstream Coroq 1.5.0 profile cannot be applied reproducibly (37,795 functions lack
  profile data even on a clean 1.5.0 baseline); this candidate's engine is instead built with a profile recorded on the
  frozen final Indica engine and verified with the upstream build gates (0 functions without profile data, 0 mismatched,
  size guard passed). **PGO restoration gate: Stable blocked until PGO restored/verified** — restored and verified for
  this handoff; no live in-game benchmark was run for this candidate.


## New

- GeForce GTX 10 and Radeon RX 5000 cards are now accepted. They have no mesh shaders, which draw most of the game, so Indica emulates them; ray tracing stays off. Tested on a simulated card only: nobody has played on a real one yet. If you have one, tell us how it runs.
- Trying a preset no longer costs you your own settings: they stay in the list as "Custom", and picking it brings all of them back, even days later. It works in the launcher and in the in-game menu (F10).
- New keyboard setting for cars, bikes and boats, "Accelerate key": on "Gradual", the throttle opens over 0.7 seconds while you hold the key, as with a controller trigger. It stays on "Instant" by default, as before.
- Controller buttons can now be different on foot, in a vehicle, in a boat and in a plane or helicopter. Choose which ones to change in the new "Buttons for" list, in the launcher or the in-game menu (F10). The game switches by itself when you get in or out.
- New choice in "FSR version", "FSR 4 Light": cleaner edges than FSR 3.1, at a smaller FPS cost than full FSR 4. Radeon RX 6000 and 7000 now offer both; GeForce GTX 16 and newer and Arc offer FSR 4 Light only. If the driver refuses them, the game switches to FSR 3.1 instead of crashing. Not tested in game on these cards yet.

## Changed

- More FPS: 66 instead of 61 in the city and 61 instead of 55 on the highway, where slow frames (25 ms or longer) are at least halved (RTX 5080, 16-core Ryzen 9 9950X3D, 1440p, upscaling off).
- CPUs with 6 or 8 cores and two threads per core: more FPS when the CPU is the bottleneck. With 6 cores, 44 instead of 41 in the city and 45 instead of 38 on the highway, and fewer stutters; with 8, 55 instead of 52 and 52 instead of 47. Measured on our PC limited to 6, then 8 cores (RTX 5080, 1440p, upscaling off).
- Frame Warp with frame generation: some frames were dropped before reaching the screen, which made motion uneven. They are now shown in turn: 82 FPS instead of 53 in the city and 78 instead of 48 on the highway, generated frames included (measured on an RTX 5080, ×2).
- Smoother frame generation on GeForce cards: a finished frame could get stuck for 11 to 38 ms before reaching the screen, ten times in about two minutes. It now waits 8 ms at most (measured on an RTX 5080 at 1440p, with DLSS and ×2 frame generation).
- Lower VRAM usage on cards with 8 to 10 GB: up to 0.4 GB less with the same image, which leaves more room for textures (measured at 1440p with Series X, on a simulated 8 GB card).
- Lower RAM usage: the game takes up about 2 GB less than in 1.4.2 (measured in the city with upscaling off, on a PC with 64 GB: 10.3 GB instead of 12.2).
- Small stutters: one of their causes is gone. Indica now clears out unused textures without making the game wait. When the PC is short of memory, Indica should also free some without holding up the game.
- Cards with 6 or 8 GB of VRAM: the shaders used in your last sessions now stay ready. Before, Indica let them go once VRAM was 60% full, and the game had to wait for them again. When VRAM is nearly full, Indica is also much faster at finding textures it can free.
- Faster startup and loading: the game window appears 0.5 to 1.1 seconds sooner on an RTX 5080. A shader the game is waiting for is also compiled before the others now, which should save up to 1.5 seconds of loading on a PC with 32 GB of RAM, and more when RAM is nearly full.
- Shorter freeze when you switch DLSS, FSR or XeSS modes in game, especially with DLSS.
- Radeon RX 6000, 7000 and 9000: the shaders for lighting and sun shadows are now much lighter, and one that took 37 to 106 seconds to compile takes 3 to 5. On RX 6000 cards with 8 GB or less, ray tracing also uses less VRAM. We haven't measured the effect on FPS on a real Radeon yet: tell us what you see.
- Integrated graphics that share the PC's RAM, as in many laptops and handhelds (Radeon 780M and 890M, Intel Arc 140V): Indica now writes the game's data where the GPU reads it, instead of copying it again for every frame. That means less work for the CPU and RAM, with the same image. Tested on an AMD chip, but nobody has played on one yet.
- DLSS Ray Reconstruction: reflections on polished floors are sharper. In our tests on an RTX 5080 with the same denoiser setting, windows reflected in tiled floors showed 1.2 to 2.5 times as much detail, and 1.2 to 1.6 times on wood. Streets at night, cars and water look the same.
- Confirmed: DLSS 5 works on a real RTX 4090. It remains experimental on RTX 40 cards, and we have not measured yet how many FPS it costs on them.
- On PCs with 16 GB of RAM, shader preparation on "Maximum" now uses nearly every CPU thread, so it should finish much sooner. With 3 to 5 GB of free RAM, it used only 2 to 6 threads out of 16.
- Shader preparation is shorter with ray tracing off, or on cards that can't do it: the 1,000 shaders that only ray tracing needs are now skipped. With AMD's driver, that is 36% less work. If you turn ray tracing on later, they are prepared then.
- Better advice in the launcher: before your first benchmark, the recommended settings now follow what players measured on cards like yours. The launcher also tells you when your RAM runs in single channel, at half its speed, and what to do about it. It also warns you when a 13th or 14th gen Intel Core needs a BIOS update to keep games from crashing.
- Importing saves works better: the launcher finds them in more places, OneDrive and removable drives included, offers the ones that are further along in the story, and a damaged save no longer blocks the others. Your own saves are backed up first. Imported saves now keep their own date, so the latest one is really the latest.
- For everyone: shaders have to be prepared again after this update, at the first launch and only once. The launcher tells you how long it takes. In return, the first loading screen no longer waits for shaders the game never used in our tests: in one of them, that wait took 20 seconds.

## Fixed

- CPUs with 6 cores or fewer: loading could get stuck for good before the world appeared, because some reads from the drive were put on hold and never resumed. This bug, present since version 1.3.0, is fixed.
- With frame generation on GeForce cards, the game could stay much slower than usual for a whole session. This should no longer happen.
- GeForce RTX 50 with DLSS frame generation: the scenery no longer warps when you turn the camera fast, and cars and pedestrians no longer leave trails. DLSS now gets the game's motion data at the right scale. Thanks to BenchTests4K for the report and the tests.
- Frame Warp with frame generation: the image no longer flickers or jerks when you turn the camera. The view jumped forward, and sometimes back; it now turns evenly, frame after frame (tested in game on an RTX 5080, ×2 and ×4).
- At the longest draw distances (four times the console's): the game could crash after a few minutes because two of its internal lists were full. They are now up to four times larger, on every card. If one still fills up, part of the scenery is briefly missing, but the game goes on.
- At night, headlights no longer draw rings that move with the car on concrete roads.
- With ray tracing off, as on GeForce GTX, Radeon RX 5000 and Intel Arc cards, shaded streets are no longer almost black in daylight.
- Cards with at least 12 GB of VRAM and Resizable BAR: fixed one cause of the occasional 40 to 100 ms stutters while driving.
- Your PC no longer goes to sleep while shaders are being prepared, except on battery. Windows 11 can do so after 5 or 15 minutes without mouse or keyboard input, and the preparation then stopped until you came back. If Windows clears the shader cache of an NVIDIA card, Indica should now prepare the shaders again at the next launch instead of compiling them while you play.
- In long sessions, DLSS Ray Reconstruction no longer turns itself off until you restart the game. The game also no longer risks closing when your PC wakes up from sleep. If DLSS, XeSS or frame generation can't start for lack of memory, the game now tries again by itself instead of leaving them off.
- Radeon RX 7000 and 9000: fixed shaders that could make the graphics card stop responding a few seconds after the city appeared. These crashes should be gone, but nobody has checked on a real card yet: tell us if you still get them.
- Intel Arc A cards such as the A380 and A750: wire fences, foliage, clothes, car paint, distant hair and many see-through surfaces that were missing now show up. All Arc cards also free unused VRAM sooner. Tested on a simulated card only: if you have one of these cards, tell us whether everything is there.
- Above 60 FPS, characters no longer turn or change pace too fast. The game's timers, which ran a few percent slow, now keep the right time.
- Tapping Shift to sprint no longer opens Windows' Sticky Keys window over the game. On PCs set up to type Chinese, Japanese or Korean, the input window no longer opens either when you press a key to play. The screen saver stays away too while you play with a controller.

## Known issues

- Not tested on real hardware yet: GeForce GTX 10 and Radeon RX 5000 cards, this version's changes for Radeon and Intel Arc, lower latency with frame generation on both, DLSS 5 on RTX 40 cards other than the RTX 4090, and the fix for DLSS frame generation on RTX 40. If you have one of these cards, tell us how it runs.
- This update can be slow to download while many players are getting it at once. From the next one on, updates come from a much faster server.
- Ultrawide preset: the 5120×1440 32:9 PS5 Pro-class profile has not yet been validated on RTX 4090 hardware.
- Build note: the shipped upstream Coroq 1.5.0 profile cannot be applied reproducibly (37,795 functions lack profile data even on a clean 1.5.0 baseline); this candidate's engine is instead built with a profile recorded on the frozen final Indica engine and verified with the upstream build gates (0 functions without profile data, 0 mismatched, size guard passed). **PGO restoration gate: Stable blocked until PGO restored/verified** — restored and verified for this handoff; no live in-game benchmark was run for this candidate.

# Indica 1.4.2

Stable channel · 23 December 2026

## Changed

- GeForce with Reflex on and frame generation off: from 57 to 61 FPS in the city and from 50 to 54 FPS on the highway (RTX 5080, 1440p, upscaling off), for about 2 ms more latency.
- The "Loading the world" message now disappears as soon as the world is ready. Before, it could stay on screen for up to 25 seconds.
- Lower RAM usage while you play: the launcher frees about 150 MB for the game, and Indica itself needs less on PCs with 24 GB or less.
- Radeon cards: the game should no longer freeze when FSR frame generation starts (RX 9000), and ray tracing is now set up during shader preparation instead of mid-game.
- Clearer settings in the launcher and the F10 menu: names and descriptions now use the words players use, and the launcher no longer cuts off long names in narrow windows.
- F9 panel: in the advanced view, the info at the bottom now fits on a single line and is easier to read.
- When you uninstall Indica, you can now also remove your settings, saves and shader cache. Settings and saves go to the Recycle Bin.
- No need to prepare shaders again after this update: the ones from 1.4.1 still work.

## Fixed

- Switching DLSS, FSR or XeSS modes no longer flashes a white or zoomed-in frame, and closing F10 afterward no longer causes a stutter.
- Shaded areas no longer turn too dark for a second or two after switching DLSS, FSR or XeSS modes.
- Fewer double stutters: fixed the ones that kept coming back at the same spots when VRAM usage was high, and with frame generation, one stutter should no longer trigger another right after.
- DLSS 5: street lights, lit signs and red beacons no longer turn gray at night, with no measurable performance cost.
- F9 and F10 should no longer cause stutters of up to 160 ms when the GPU is busy.
- Fixed several crashes caused by errors in the game's scripts, which run missions and events. When a script hits an error, it now keeps going in many more cases instead of stopping.
- Indica's launch window now stays up until the game appears, instead of sometimes leaving a black screen for a second or two. It also no longer covers other windows as it closes.
- Less shader compilation stutter: shaders compiled while the world loads are now kept for later sessions, and Ray Reconstruction is ready in advance on RTX 50 cards even when VRAM is nearly full.
- Saves no longer go missing from the game's list, and saving no longer fails, while an antivirus or backup tool is using an older version of the file.
- After you restore or delete your saves, the launcher no longer fails to open when an antivirus or another program is still using one of the old files, or when one of them is read-only.
- Double-clicking Quit game in the F10 menu no longer closes the game before you can confirm, and double-clicking Play in the launcher no longer opens the log.
- The DLSS 5 help text no longer suggests that you need to download a file: it comes with Indica. If it is missing, F10 and the launcher tell you, and the launcher offers a Repair button.

## Known issues

- The script fixes have not been tested in a mission yet: one that is already stuck may stay stuck.
- Still untested on real hardware: the Radeon changes above, and lower latency with frame generation on AMD and Intel. If you have one of these cards, let us know how it runs. DLSS 5 on RTX 40 is now confirmed on an RTX 4090.

# Indica 1.4.1

Stable channel · 23 December 2026

## Changed

- With DLSS or FSR frame generation, latency drops from 92 to about 70 ms in the city and from 98 to about 80 ms on the highway, on a GeForce RTX 5080. Measured from the start of a frame to its display, at 1440p with DLSS Quality, Ray Reconstruction, DLSS 5 and ×2 frame generation.
- Nothing to turn on: Indica lowers latency whenever it generates frames, on GeForce, Radeon and Arc cards, even with low latency set to Off, except while Anti-Lag 2 or XeLL is active. On an RTX 5080, it costs about 0.5 FPS out of about 40 rendered.
- While Indica lowers the latency, F9's advanced view shows its name instead of Reflex, which stays on. On AMD and Intel cards, F10 and the launcher show it too, next to Anti-Lag 2 or XeLL.
- Shorter freeze when you change the DLSS, FSR or XeSS mode in game: 0.6 to 1.2 seconds instead of 0.9 to 2.5 on a GeForce RTX 5080. DLSS 5 no longer reloads its model, but a few stutters can still follow for a few seconds.
- The game should start a little faster: the checks before each launch take less time.
- Intel Arc: XeSS, which Auto picks on these cards, now gets ready during loading. It used to freeze the game when you entered the world.
- When Windows has to enlarge the page file, more memory stays free for the game and your other programs. Indica also keeps Windows from shrinking the file, only to enlarge it again.
- When VRAM is nearly full, the game should stutter less at high speed.
- DLSS 5 now needs about 150 MB less free VRAM, so it can run a little more often on a nearly full card. Ray Reconstruction also uses slightly less.
- With upscaling off, F10 now shows the resolution of each of the game's render scales, like the launcher.
- No shader recompilation: the shaders prepared with 1.4.0 are kept.

## Fixed

- The game's scripts can now keep running after an error. Before, a mission could get stuck, and after many errors the game could close by itself.
- The render resolution shown in F10 and the launcher is now exact, in every upscaling mode and at every percentage. Before, it could be a few pixels off.
- F10 and the launcher no longer name the wrong upscaler when upscaling is off and frame generation is on.
- F10 always showed Frame Warp as paused. It now tells you whether it works in the game.
- F10 now gives the real reason when DLSS 5 pauses. It used to blame full VRAM even when other programs were filling it or the GPU was slowed down.
- RTX 40: to unlock ×3 frame generation and above, F10 now points to its own setting instead of sending you to the launcher.
- Series S: the PS5 Pro preset no longer disappears from the list. It is grayed out and tells you to choose Series X first.
- F10: long searches and long values are no longer cut off.
- Launcher: after you choose from a list, the mouse wheel or a typed letter no longer changes your choice by accident.
- Launcher: a settings search with no results now says so clearly. In the light theme, a running game's dot in the log window is no longer red, as if something had gone wrong.
- When you change the language in F10, the launcher now always switches too, as soon as the game ends.
- Skipping the setup on first launch no longer leaves you without the recommended settings for your PC. Existing installations keep their settings.
- When an antivirus blocks an update, the launcher no longer retries every ten minutes. It tries twice, then waits until you choose Check now.
- With RR reflection denoisers set to Strip, reflections stay noisy for less time when Ray Reconstruction skips a few frames.

## Known issues

- The lower latency with frame generation has only been measured on a GeForce RTX. The method is the same on every card, but its effect on AMD and Intel is not known yet.
- RTX 20 and 30: the lower latency does not apply to DLSS frame generation, where Reflex keeps its role.
- DLSS 5 has still not been tested on a real RTX 40, only on an RTX 50 simulating one. If you have an RTX 40, tell us what F10 shows under DLSS 5.

# Indica 1.4.0

Stable channel · 23 December 2026

## New

- DLSS 5 on RTX 40 (experimental, off by default): NVIDIA only offers it on RTX 50. NVIDIA's file is left untouched, the model is compiled for your GPU during loading, and F10 tells you why if it cannot run.
- Intel Arc: Auto now uses XeSS frame generation, up to ×4 instead of ×2 with FSR, if frame generation is on when the game starts.
- Frame Warp (experimental, off by default) is now available on every graphics card, not only RTX. It makes the camera feel quicker.
- The performance panel (F9) now shows GPU temperature and clock speed on AMD and Intel cards too. The benchmark also records their clock speed.
- Settings › This PC now warns you when Windows' power mode slows down the CPU, when your monitor is plugged into the wrong graphics card, or when it runs below its best refresh rate.
- The settings search now also finds settings hidden by another one. It tells you which one hides them and takes you there.
- When the launcher warns that your settings are too heavy for your graphics card, its button now opens the exact setting to lower.
- On F10's Overlay page, hold C (LT on a controller) to see the F9 panel over the game while you adjust it.
- Series S: full-resolution reflections are now available when ray tracing is on.
- Command line: coroq-cli settings now shows and changes every game setting.

## Changed

- From 54 to 59 FPS in the city and from 47 to 52 FPS on the highway, on a GeForce RTX 5080 with upscaling off: each frame now takes less CPU time.
- RTX 50: the game no longer freezes for 9 to 14 seconds as you enter the world the first time DLSS runs. That work is now done during loading.
- The launcher's animations now pause while you play. Behind the game, they used to take 2 to 3% of a GeForce RTX 5080.
- The brightness and HDR sliders in the game's own menu and in F10 now control the same settings. Your last change is the one that counts, and it is saved.
- Series X and Series S now keep their own prepared shaders: switching back to one no longer means preparing them again.
- When you flip through the upscaling modes, the game now changes resolution only once, after the last one, instead of at every step.
- If you never chose an upscaling mode, the launcher, F10 and the game now use the one recommended for your graphics card, instead of Quality on every card.
- F10 and the launcher now show the choices of a setting with the same names, order and descriptions, and count a preset's changes the same way.
- With 24 GB of RAM or less, shader preparation now uses the whole CPU when it is set to Maximum, or when you have to wait for it before playing.
- When Windows manages the page file, Indica now asks for a larger one before memory runs out.

## Fixed

- Series S: no more jagged edges with upscaling off. The image is smooth again, as on the console.
- Radeon: fixed a crash on RX 6000 cards when an object was still loading with ray tracing on, and a freeze on the RX 7900 XT when a car threw up plants.
- The game no longer freezes when a shader is missing because the PC ran out of memory or the GPU rejected it.
- Since 1.3, some objects could be missing at high speed on PCs with plenty of free memory. This is fixed.
- Intel Arc: compiling shaders no longer freezes a B580 on a PC with 16 GB of RAM. In the city, on a B580 or 140V, the game also no longer waits for the GPU in the middle of each frame.
- FSR no longer shows a corrupted image after a resolution change.
- On PCs low on memory, characters no longer lose their tattoos and badges, and their skin no longer turns black.
- With ray tracing off, the phone's screen is no longer too dark indoors.
- Distant buildings no longer flicker in reflections on Series S, or with Ray tracing quality on Low.
- Integrated graphics: textures could be left with only 64 to 210 MB. The memory shared with the PC now counts too.
- Laptops with two GPUs: Indica no longer mistakes which one drives the screen, and frame generation no longer restarts in a loop.
- A 16 GB PC is no longer mistaken for a smaller one when its integrated graphics reserve some RAM. It could get less streaming memory, or be advised to use Series S.
- GeForce GTX 16 cards are no longer treated as RTX 20 cards. DLSS was chosen for them, although they cannot run it.
- F10: Console can now be changed even when the game was started from the launcher.
- A language chosen in F10 while the launcher was closed is no longer undone the next time you open it.
- Choosing an ultrawide monitor in the launcher no longer sets the aspect ratio to 16:9.
- The F9 panel and the key bindings no longer go back to their defaults for a second while another program is using the settings file.
- Frame generation now pauses in the game's menus on every card. The option was offered on all of them, but only worked on RTX 20 and 30.

## Known issues

- DLSS 5 on RTX 40 has only been tested on an RTX 50 simulating one, not yet on a real RTX 40. If you have one, tell us what F10 shows under DLSS 5.

# Indica 1.3.2

Stable channel · 23 December 2026

## Changed

- Upscaling mode is now a list in F10 and the launcher, with each mode's render resolution next to its name.
- Shorter animations in the launcher: a page shows as soon as you open it. In F10, the marker now slides to the page you choose.
- New look for the launcher's What's new and About pages.
- When Windows blocks the settings file, F10 and the launcher now tell you which file it is.
- Series S: the aspect ratio can now be changed in F10 too, not only in the launcher.
- Command line: coroq-cli can now set the upscaling mode and sharpness for XeSS too.
- New program icons: just the logo, without the copper square.

## Fixed

- Closing the game with F10 open no longer loses the changes waiting for Apply: they are saved for the next launch.
- Changes made on the Settings page of the game's own pause menu are no longer lost if you close the window without leaving that page.
- With the F9 panel on, its numbers no longer move behind the F10 menu, and the menu keeps its FPS counter.
- The launcher no longer overwrites your settings with the defaults when it cannot read their file. It tries again, then tells you why, and keeps a damaged file aside.
- Your settings now apply even if an antivirus or another program is holding their file when the game starts. Before, the game used the defaults and ignored your F10 choices from then on.
- Choosing a resolution in the launcher no longer locks Resolution in F10, and a resolution chosen in F10 now shows in the launcher.
- If you have not chosen an upscaling mode, the game now renders at Quality, as the menus show, instead of Performance. The image is sharper but FPS are lower: choose Performance to get them back.
- Changing presets no longer turns off NVIDIA Reflex or upscaling. In the launcher, resetting Upscaling no longer turns it off either.
- When you apply several changes at once in F10, such as DLSS and ×4 frame generation, it no longer skips one without telling you.
- With no aspect ratio chosen, the launcher now shows Screen (auto), like F10, since the game follows your screen's shape. It used to show 16:9, and its reset button set 16:9.
- A setting reset to its default in F10 no longer counts as a change in the launcher.
- F10: Background opacity now starts from the current value. Before, one press was enough to lose the default, 88%.
- Shaders found while you play are now prepared right after you quit, instead of at the next launch.
- Presets with Ray Reconstruction can be imported again.
- F10 no longer refuses every change on the Display and Sound pages when that part of the settings file is empty.
- F10: when settings cannot be saved, Restart the game now tells you why nothing happens.

## Known issues

- Settings already lost with an earlier version do not come back. Please set them again.

# Indica 1.3.1

Stable channel · 22 December 2026

## New

- Texture sharpness, a new setting in F10 and in the launcher, applies while you play: Sharp, Soft for less shimmering on fine patterns, or Off.
- Full-resolution reflections, with ray tracing and Series X as the console: sharper, at a lower frame rate. They are off by default, and apply the next time the game starts.
- From the next version on, an update usually downloads only the files that changed. From 1.2.9 to 1.3.0, that would have been 26 MB instead of 445.
- F10 says which sound output plays when it is not the one you chose, and why.
- After a crash in the NVIDIA driver with frame generation off, the launcher says what helps: updating the driver and, if it happens again, turning on Developer Mode in Windows. A button opens the right page.

## Changed

### Performance and memory
- DLSS 5 (experimental, RTX 50 cards) loads in the background, during the loading screen when there is room for it. Before, the picture stopped for 0.1 to 0.3 seconds each time. With DLSS upscaling or DLSS frame generation, that still happens when you change the DLSS 5 working size while playing.
- DLSS 5 on Auto keeps its other sizes ready when there is room, so going from one to another is immediate.
- Nearly full graphics card: an emptied block of textures is reused, and objects that go to the PC's memory take small blocks. Making a large block held the game for 20 to 110 ms each time.
- PCs with more than 24 GB of memory: when Windows runs short of it, the textures kept in reserve go first, so DLSS 5 pauses less often.
- In dense streets, the processor has less to do for each picture: about 9% more frames per second downtown where it sets the pace.
- While no controller other than Xbox's or PlayStation's is connected, the engine looks for one 62 times a second instead of 1,000.

### Sound
- When the output you chose refuses the game's sound, the game asks again by itself and goes back to it once it accepts.

### Launcher, F10 and controls
- When DLSS, FSR, XeSS or frame generation is not available, F10 and the launcher say why in your language.
- What the frame rate limit counts, displayed or rendered frames, is chosen right under the limit again, in the quick settings too. It only showed in Graphics, with frame generation on.
- The frame generator and automatic generation can be chosen again before generation is turned on. With ray tracing off, Ray Reconstruction stays in the list, locked, with the reason.
- In French, one word for one thing in the launcher, F10 and the guides. In every language, units, dates and keys are written the usual way.
- In a small window or at a large display scale, the launcher shows whole words, and the list of settings has more room.
- In the launcher, pages, tabs and settings glide into one another. On a game's page, its picture, its cover and the Play button follow.
- Key files accept MB4, MB5 and Bksp for Mouse4, Mouse5 and Backspace.

## Fixed

### Crashes and content
- The game could fail to start when shaders were left to prepare, with Load the shaders at game start on: the preparation window stopped the launch.
- The game could close when it looked for the ground under a character, for example during a teleport.
- The game could close when it changed content while part of its navigation data was still in use.
- After a change of game mode, content loaded again could lack some of its files.
- Some crashes left a report of a few lines only, which said little about their cause. They now leave a full one.
- A save made while the game was closing, or held for long by an antivirus, could be left unfinished. The game now waits for it longer before it ends.
- An old save folder put back beside the save in use was deleted at the next start. It is now kept aside, whole.

### Picture and video memory
- A texture refused when memory ran short stayed black or blurry until the game loaded it again. The engine now asks for it again once there is room.
- With DLSS Ray Reconstruction, reflections on water could shimmer at night.
- With DLSS Ray Reconstruction, many pictures went without the distance of what the reflections show. They now have it too.
- With DLSS 5 on, Restart the game in F10 brought it back without DLSS 5.
- On a card without enough memory for it, DLSS 5 was loaded and removed again and again, with a hitch each time. It now comes back only once there is room for it to stay.
- On a card with 10 GB or less, the city could drop to 1 or 2 frames per second when Windows was almost out of memory. What does not fit on the card now still goes to the PC's memory.
- Windows can report a video memory budget of zero for a moment. The game then took the card for full.
- Screens wider than 16:9: the choices that open beside an object, such as a fridge or a shop counter, could be out of place or cut off.
- The Texture level bias setting is gone: it changed nothing in the game.

### Sound
- Going through the sound outputs in F10 with the arrows left the sound on the first of them.
- In Chinese, the name of a sound output could show a question mark in place of a character.

### Controls
- The camera could stop following the mouse, until the game was restarted, after an overlay opened and closed in less than a second.
- The mouse movement made during a short hitch was lost, and the view did not turn. For hitches of up to a quarter of a second, it now turns as soon as the picture resumes.
- Held all the way down, L2 and R2 of a DualSense or a DualShock 4 could stop just short of the full value.
- With the arrows, the internal resolution got stuck at 77%: at that value, its row went away from under the cursor.

### Launcher, reports and F9
- The simple view of F9 went on showing a memory alert closed with F11.
- When an antivirus held or removed an update, the launcher said that it was not a Indica package. It now says what happened.
- The launcher could say that Indica's NVIDIA profile was missing or changed, and ask for administrator rights, when nothing was wrong with it.
- Reports could keep an IPv6 address, in whole or in part. Every form of these addresses is now masked.
- Behind a maximized launcher, a Windows taskbar that hides itself no longer came up.
- In the launcher, an outline appeared around whatever you clicked, and was cut at the top in the side bar. It now shows only with the keyboard or a controller, and in full.

---

# Indica 1.3.0

Stable channel · 22 December 2026

## New

### Launcher
- A redrawn launcher, with one Play button for each game. When a repair, an update or the shaders have to come first, the button says so and does it.
- A Performance tab on each game's page: live figures for a second screen, your benchmark runs, two runs side by side, and past sessions.
- Repair compares Indica's files with those of its version and replaces the missing or damaged ones. Your games, saves and settings are left alone.
- When the game stops, the launcher says what happened and what to do, in your language.
- In Settings, you choose the update channel, whether a new version is downloaded, only announced or not looked for, and whether What's new opens after an update.
- Saves: export several at once, name your copies and delete a single one. Mods: drag them into their load order, and see why one did not load.

### Performance panel (F9)
- F9 shows the frame rate in large figures, with the curve of frame times, the 1% low and, in orange, what holds the game back. Its advanced view follows the picture from its render size to the screen.

### In-game menu (F10)
- F10 has seven pages, the settings you change most first, and a search over all of them. On Graphics and Display, hold C, or LT on a controller, to see the game while you change a setting.
- Presets for the whole picture, in F10 and in the launcher: Console, Balanced for your PC, Quality, Performance, PS5 Pro and your own. Undo brings back what you had.

### DLSS 5
- DLSS 5 (experimental, RTX 50 cards): every setting applies while you play, with a strength and up to three passes. Auto lowers its working size when the card cannot keep up.

### Controls
- Planes and helicopters turn with A and D without opening the phone. Roll and fire can have their own keys in flight.
- DualSense (experimental): the game's PS5 haptics, by cable or Bluetooth, to turn on in Controls.

### Picture
- An option removes the black bars of cutscenes, from the next launch.

## Changed

### Performance
- Less work for the processor in each frame, mostly where the game draws a lot, as in town.
- The game keeps its processor cores while textures load, mostly on processors with six cores or fewer.
- PCs with 16 GB of memory: the game no longer treats memory as full while Windows can still give it more. F9 stops warning about it, textures kept ready stay in memory, and shaders get more of the processor while the game loads.
- PCs with 24 GB of memory or less: the code of the shaders leaves memory once the graphics card has it, about 500 MB in the sessions measured. When memory runs out, the driver's shader cache leaves it too.
- Unpacked game files are no longer kept on the drive, where they took up to 8 GB: in our measurements, they made nothing faster. The space comes back the next time the game starts.
- NVIDIA cards: when the driver keeps a large shader cache, it opens while the game starts and no longer while you play. The start window says so.
- The video memory of a paused upscaler, frame generation or DLSS 5 is kept for its return.
- When video memory is full, Windows can move a small part of it out instead of a large block, and the game asks for it back once there is room.
- Cards with 12 GB: working images the game never uses at the same time share their video memory, which leaves more for textures.
- RX 6000 cards: two shaders of the game's indirect lighting no longer reach the driver in a form it runs slowly.
- With XeSS chosen and frame generation off, the game no longer goes through Intel's output code, which cost about 2 FPS out of 49 where it was measured. Reflex or Anti-Lag 2 works meanwhile on NVIDIA and AMD cards.
- Every processor runs the same engine again: the ones built for AMD Zen 4 and Zen 5 made no measurable difference. Indica takes 80 MB less on the drive.

### Picture and weather
- Rain falls outside missions too when the weather is wet, under a sky that follows it. F10 and the launcher can turn it off.
- Tree quality at High and Ultra keeps detailed trees farther away. Until now, both gave the game's own distance.
- FSR and XeSS are told where glass, particles and moving lights are in the picture.

### In game
- Intro movies no longer play by default. To see them, turn off Skip intro movies on the System page, in F10 or in Game settings.
- Notices come one at a time, at the top of the screen, and say what happens and what to do.
- While a benchmark measures, the game shows only the time left. The result then stays for ten seconds.

### Launcher and shaders
- You can play as soon as the Essential shaders are ready. The others are made in the background and wait while you play.
- Game settings in the launcher and F10 have the same pages, names and presets.
- At its first start, the launcher opens in Windows' language, or in the one picked in Setup.
- The launcher waits until the game ends to look for updates and download them.
- The shaders are prepared once more after this update. From now on, an update that does not change them no longer asks for it.

## Fixed

### Crashes and freezes
- The game closed by itself when no picture came for 30 seconds, for example during a long load on a busy PC. It now waits up to two minutes.
- The game could close at its start, just before the loading screen.
- The game could freeze or close when a very full scene went past the limits of its own lists.
- The game could freeze for seconds, or for good, when its threads held every processor core while they waited for each other.
- The game could close when it looked for a part of a character, a vehicle or an interior that was not there, for example while loading or in a long session.
- The game could close when it unloaded content that was still in use, for example while a save was loading or the game mode changed.
- The game could close or freeze when two of its tasks changed the body of the same dented vehicle at once.

### Performance
- With video memory nearly full and Windows short of memory, the game could give back space it had just made ready for textures, then stutter to make it again.
- Cards under 10 GB: a texture budget put back to its first choice in F10 no longer went down when video memory ran short. That choice, now called Adaptive, works again.

### Sound
- The game closed about fifteen seconds after its start, or after a change of sound output, when no output took its sound.
- No sound on outputs that refuse spatial sound, as some virtual ones do. The game plays there in stereo, or on another output, and says which.
- Center, bass and rear speakers of a 5.1 output stayed silent while headphones, or a controller by USB, were plugged in.

### Picture
- Clothes, signs, tires and roads were blurrier than the game intends, above all with DLSS, FSR or XeSS. They are sharp again.
- A frame could be drawn from data two or three frames old, shadows included.
- Windows of buildings, even near ones, and distant lamps could all light up in the same white at dusk and at night. Each window now has its own color, and some stay dark.
- A calculation error could make bright and dark specks flash on roads under headlights and street lamps.
- HDR: on a screen dimmer than the Highlights setting, the sun, lamps and neon lights lost their detail and turned white.
- Windows and windshields were black when the camera was under water.
- Flowers and other small things near you could vanish for one frame.
- The picture turned brighter or darker at once when the phone came out or went away.
- Objects could appear or vanish at once at the end of their fade, and hair could flicker at a low frame rate.
- FSR Ray Regeneration: reflections went back to noise when the camera turned a little fast.
- Global illumination quality on Low: indirect light could crawl with grain, because each frame started from nothing.
- Cards with 8 or 10 GB: colored stains could appear at night after a settings change made while the card was nearly full.
- DLSS 5 could come back from a pause before its video memory was free and pause again, or stay off for the rest of the session when the paging file was nearly full.

### Controls
- The camera could stop following the mouse, until the game was restarted, after an overlay had been opened and closed twice. The mouse wheel could bring up the wrong weapon when you turned it back.
- At pool, the keyboard could not move the cue ball straight.
- On the Controls page, keys had English names in every language. Their names are now translated.

### Performance panel and benchmark
- F9 could name the wrong limit, for example the graphics card while it was waiting for the processor.
- With some frame generators, F9 and the benchmark did not count the generated frames as displayed. A long hitch during a benchmark could also crash the game.

### Launcher and shaders
- A notice of possible stutter came at every start, even with all the shaders ready.
- The button that prepares the shaders of every game only opened a page. The launcher could close when the engine gave no count of the shaders to prepare.
- Reset to defaults left many settings unchanged. It now resets them all; language, console, keys, buttons, saves and mods stay as they are.
- Indica took a folder made by hand among the saves, such as Backup, for a save of an old version, and deleted it with all it held the next time the game read its saves. Such folders are now left alone.
- The launcher listed folders copied by hand among the saves as more saves, and deleting one of them could delete every save (the copy made just before kept them). It now lists and deletes only the game's own.
- When old copies of saves were cleared away, those you had made or named went too. They now stay until you delete them.
- When the automatic copy of your saves failed, the game did not start. It now does, and the launcher says that the saves were not copied.
- While a game ran, exporting saves or photos and naming a copy did nothing. They now work; only a new copy has to wait for the end of the game.
- Setup: Windows could list Indica twice, a launcher hidden near the clock had to be closed by hand, and a folder that already held Indica could get a second copy inside.

---

# Indica 1.2.9

Stable channel · 22 December 2026

## Changed

- RTX 50: ray tracing structures use more video memory, to avoid losing the graphics device.
- Shader Preparation runs once more after the update.

## Fixed

- Judder with frame generation when the graphics card is at its limit, for example with DLSS 5.
- Reflex could stop reading latency after a loading screen, until the game was closed.
- Flicker of lighting, cars and textures with frame generation or when video memory is full.
- Objects that could be missing for a moment while the world loads.
- Lost graphics devices with ray tracing on RX 6000 cards, and in the world on RX 7000 cards.
- An update interrupted by a shutdown is finished or undone at the next start.
- The version before an update is kept from the first online update on, so you can go back to it.
- Import from Kelvaroq: a save you already play in Indica is left alone, and an interrupted import starts again.
- Discord shows Indica's name and logo.
- `coroq-cli` commands print in a terminal again.
- What's new shows the release notes, offline too.

---

# Indica 1.2.8

Stable channel · 21 December 2026

## New

- AMD Zen 4 processors, such as Ryzen 7000 and 8000, get an engine built for them.
- DLSS 5 (experimental, RTX 50, off by default): NVIDIA's signed library now ships with Indica.
- Import from Kelvaroq: at first start, settings, library and saves left by Kelvaroq are copied to Indica.

## Changed

- Frame Warp warps every shown picture, real or generated, and redraws the interface on each one.
- With Frame Warp on, RTX 20 and 30 cards use FSR frame generation.
- Shader Preparation runs once more after the update.

## Fixed

- Artifacts with DLAA, frame generation ×2, Reflex and Frame Warp, most visible in fog and haze.
- Shadows that flickered or jumped in game.

---

# Indica 1.2.7

Stable channel · 20 December 2026

First release of Indica, a fork of Kelvaroq. Changes are listed against Kelvaroq 0.3.1-test.46. The game runs with fewer stutters and stops, and the picture is cleaner.

## Changed

### First start
- The launcher is `Indica.exe`, the command line tool `coroq-cli.exe`, and its MCP server is named `coroq` (`coroq-cli mcp --install <client>`). Environment variables start with `COROQ_`.
- At first start, settings, library and saves left by Kelvaroq are copied to Indica's folders. Shader Preparation runs once on every graphics card, and the pipeline cache is built anew.

### Performance
- Less processor time per frame, most of all in towns and interiors.
- Faster translated shaders on every graphics card.
- PCs with 24 GB of memory or more: a lighter way to bind textures and buffers, and a faster memory allocator.
- Fewer waits between the processor and the graphics card.
- Faster loading and streaming: game files go through the Windows file cache, and decoded data stays in memory.
- Texture detail is unpacked on the graphics card. Logging and audio decoding cost less.
- Shaders the game needs first are compiled first, and Shader Preparation uses several processes.
- Resizable BAR is used by default on PCs that have it.
- AMD Zen 5 processors get an engine built for them.

### Picture
- DLSS defaults to Quality. With no resolution chosen, the output is 1440 lines high.
- 16× texture filtering by default.
- Calmer, less grainy ray-traced lighting indoors.
- Ray Reconstruction stays off by default. When turned on, it gets better input and keeps the game's own reflection denoising.
- Frame generation: less smear on fast turns, and paused in menus.
- New HDR controls.

### Graphics cards
- NVIDIA: smaller ray tracing structures.
- Intel Arc: lighter command lists.
- 8 GB cards: no longer held to 1080 lines, less memory used for copies and constants, and a video memory gauge.

### Controls
- New keys: sprint, walk, aim (hold or toggle), free cursor and first person.
- Scope sensitivity and steady aim.
- Mouse steering for each kind of vehicle.
- Stick curves, the DualSense touchpad and the controller battery level.
- Walk speed setting.
- Swapped mouse buttons in Windows are respected.

### In-game menu (F10)
- F12 takes screenshots.
- Performance alerts, and the "Limited by" line shown by default.
- First-person view, and field of view on foot and in vehicles.
- Frame limits in the background and with variable refresh rate.
- Film grain, lens flares, draw distance up to 150 % and skip intro movies.
- HDR highlights, shadow depth and brightness.

### Launcher
- New layout: a games rail, tabs and a home page.
- PC checks: Resizable BAR, memory speed, graphics timeout, hard drive and conflicting software.
- The crash card names the module at fault.
- Saves show progress and play time, and saves left by other programs can be imported.
- Phone photos, screenshots, past sessions, and a components page with Repair.
- Desktop and Start menu shortcuts, and Play once without mods.
- Presets show which one is in use and can be renamed.

### Messages and command line
- A clear message when the processor lacks the instructions the engine needs.
- Every error starts with a code, such as `gpu.device-lost`, then says how to repair it. `coroq-cli explain <code>` says more, and `coroq-cli schema` lists the codes.
- Log lines read the same everywhere: time, level, subject, then plain words.

## Fixed
- A stop at start that happened about once in 22 launches.
- A shader that fails no longer ends the session.
- The game recovers when storage or video memory refuses a request.
- Damaged shader cache entries are rebuilt.
- The short hitch every five seconds while driving.
- Black bars in the sky at dawn and dusk, blocks in sun shadows, squares in fog and indoors, blocky lamp shadows, black skin, dark interiors and flickering distant windows.
- Backlit hair no longer glows, and smoke no longer blinks.
- The dim picture at start with HDR.
- Frame generation comes back after Alt+Tab.
- AMD: hangs when entering the world on RX 7000 cards, and with seven older shaders on RX 7000 and RX 9000 cards. RDNA 4 effects are back.
- Intel Arc: glass and hair are drawn again.

## Known issues
- The first start copies the data left by Kelvaroq. With many benchmark results, it takes a moment.
