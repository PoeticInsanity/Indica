<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="engine/assets/brand/indica-lockup-dark.svg">
    <img src="engine/assets/brand/indica-lockup-light.svg" width="520" alt="Indica — violet leaf cluster above the drawn INDICA wordmark">
  </picture>
</p>

<p align="center">
  <b>Console compatibility runtime for Windows x64, written in Rust on DirectX 12.</b><br>
  <sub>Indica Classic 0.4.0 RC1 public prerelease (package 0.4.0-rc.1, display 0.4.0 RC.1; frozen optimized engine from the internal Alpha 1 preview) on Coroq 1.6.1; current public stable release is Indica 0.3.3 (26 December 2026) on Coroq 1.5.1. Coroq 1.6.1 is GPL-3.0-or-later and itself a fork of Kelvaroq.</sub>
</p>

<p align="center">
  <img src="docs/assets/brand/badge-version.svg" alt="Version 0.4.0 RC.1">
  <img src="docs/assets/brand/badge-license.svg" alt="License: GPL-3.0-or-later">
  <img src="docs/assets/brand/badge-windows.svg" alt="Platform: Windows x64">
  <img src="docs/assets/brand/badge-rust.svg" alt="Rust 1.98.1">
</p>

<p align="center">
  <a href="https://github.com/PoeticInsanity/Indica/releases/latest">Stable releases</a> ·
  <a href="https://github.com/PoeticInsanity/Indica/releases/tag/v0.4.0-rc.1">0.4.0 RC1 prerelease</a> ·
  <a href="https://git.gtahub.st/PoeticInsanity/Indica/releases">GTAHub mirror</a> ·
  <a href="launcher/docs/overview.md">Documentation</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

> [!NOTE]
> Indica contains no game. It runs only a game you own, from your own lawful copy of its Xbox Series version.
> Indica never supplies, downloads or changes game files.

> [!NOTE]
> **Public prerelease - Indica Classic 0.4.0 RC1** (package `0.4.0-rc.1`, display `0.4.0 RC.1`) is a public prerelease on the complete Coroq 1.6.1 base using the frozen verified optimized engine and watch from the internal 0.4.0 Alpha 1 preview (no new PGO profile or engine rebuild for RC1). It is published as a GitHub prerelease and mirrored on GTAHub; no update feed carries it. **Indica 0.3.3 remains the current stable release** (26 December 2026, Coroq 1.5.1) and the signed stable update feed continues to offer it. No stability or performance claim is made. RC builds enable F10 achievements and notices by default; a genuine new game now dates and notices its first live unlock immediately, existing or imported saves keep the 60-second quiet catch-up, and an embedded unlock MP3 plays once per confirmed live unlock while the launcher stays running. The frozen engine and watch binaries keep internal `0.4.0-alpha.1` metadata while the launcher, CLI and package report `0.4.0-rc.1` / `0.4.0 RC.1`. The unlock sound is a user-supplied MP3 with unverified redistribution terms, and no licence is claimed for it. See [What's New](#whats-new-in-indica-classic-040-rc1).

> [!IMPORTANT]
> **Released stable — Indica 0.3.3 is the current public stable release (26 December 2026), based on the complete Coroq 1.5.1 base.** It follows Indica 0.3.2, which remains available and is superseded by 0.3.3; Indica 0.3.1 remains available and is superseded, and Indica 0.3.0 remains the previous stable release. Release title is **Indica 0.3.3** only. It is published on GitHub Releases, mirrored on GTAHub and offered through the signed stable update feed (`indica-update-stable` in Settings > Updates). Its engine is a
> **fresh-profile PGO build**: profile `engine/pgo/coroq.profdata`, 17,813,536 bytes, SHA-256 `1ec5af7148154a369948b2273bdd39bc6eb96987ce54aee656f25573dd863f04`,
> captured on two fresh routes (six-zone reference route: 9,417 functions; five-zone varied-weather route: 8,513 functions; 47,042 functions in coverage, 9,512 ran, `error_count=0`), and
> passed the strict gate (0 functions without profile data, 0 mismatches, documented `COROQ_PGO_MAX_FUNCTION_KB=1280` override, freshness and size guards) with exit 0. Optimized
> `coroq-engine.exe` is 50,143,232 bytes, SHA-256 `8d035a4fec229a36f703ef191d9e441eda50fa32785007711bdbdd60df8f06e3`; `coroq-watch.exe` 233,984 bytes, SHA-256
> `c46d8cfad89eb98ce571afb5449d31f512489e58396750850ba93fe51a8c9e41`; `PGO-REPORT.txt` 1,042 bytes, SHA-256 `b0842e8f9e4d5467ba4a10f0e2dedaf323f1398e41834b91b1754912a6936d90`.
> Earlier PGO records for the frozen T1905 upload-ready 0.3.3 candidate are that frozen candidate's history/evidence, not this release; no live gameplay, installer or update-feed validation is claimed.
> The release pins Homestead 0.4.1 as a download-on-toggle QoL catalog entry (default OFF, never bundled; optional Christmas pack excluded; non-MIT licence). Indica does not seed Homestead preferences; set **Settings > General > Controller shortcut > Off** manually.

**On this page:** [What's New](#whats-new-in-indica-classic-040-rc1) · [About](#about) · [Highlights](#highlights) · [Requirements](#requirements) · [Install](#install) ·
[Updates](#updates) · [Build from source](#build-from-source) · [Repository layout](#repository-layout) ·
[Documentation](#documentation) · [Contributing](#contributing) · [Security](#security) · [License](#license) ·
[Help and community](#help-and-community)

## What’s New in Indica Classic 0.4.0 RC1

**Indica Classic 0.4.0 RC1** (package `0.4.0-rc.1`, display `0.4.0 RC.1`) is a **public prerelease** on the complete **Coroq 1.6.1** base, compared with stable **Indica 0.3.3** on Coroq 1.5.1. It is available as a GitHub prerelease and mirrored on GTAHub. **Indica 0.3.3 remains the current stable release**, and its signed stable update feed continues to offer 0.3.3; no update feed carries RC1. No stability or performance claim is made. The full player-facing details, hashes and disclosures are in the [0.4.0 RC.1 release notes](launcher/RELEASE_NOTES.md).

### Indica Flow: an extra real frame, not frame generation

- **Indica Flow** (upstream 1.6.0's "middle image") makes the game's renderer draw **one more real frame between two of the game's frames**. It is **not frame generation**: DLSS, FSR and XeSS frame generation create frames from existing rendered frames. Indica Flow can run by itself or, where supported, together with frame generation.
- **Where it is:** in the launcher on the game's **Graphics** page under **Frame rate**, right above **Frame generation**; in game in **F10 > Graphics**, also above **Frame generation**. Choices are **Auto** (default), **On** and **Off**. **Minimum game frames** sets how many of the game's own frames it must leave. F10 says why it paused; **Indica Flow in F9** (off by default) counts frames from it.
- **Costs and limits:** helps most when the processor limits the game, used 1.1 to 1.3 GB more RAM on the upstream test PC, reduces the game's own frame rate and can add up to about 15 ms controller latency. With frame generation it is unfinished (possible stutter or later controls; set it Off). It needs the screen on the game's graphics card (not hybrid or virtual displays), does not work with DLSS frame generation on RTX 20 and 30 or with AMD FSR Ray Regeneration, and upstream lists rare one-frame visual artifacts and other known problems.

### Upstream 1.6.0 and 1.6.1 changes

- **Graphics and picture:** **HDR look** and **Color filter**; **Ray Reconstruction reflections: Sharp** with optional **Reflection grain filter**; **Steadier bounced light**; RCAS sharpening for DLSS; **XeSS FG x3 and x4 (unofficial, off by default)**; **Lighter DLSS (unofficial, off by default)** for RTX 20 and 30; **MFG Unlocker version** 1.7.3 or 1.8.1; **16:10** aspect ratio and 80 FPS cap. Upstream 1.6.1 fixes sky and ground squares with **Dark screen edges** off and restores **Heat haze** off; shaders prepare once more at the first launch after updating, which can take minutes.
- **Controls, launcher and mods:** new bindable **Focus** key (Caps Lock default) and **DLSS 5 on or off** key; expanded **DualSense** options (light bar, wanted-star player lights, haptics, experimental speaker, touchpad map, speed limiter on R2 and trigger vibration); **Portable mode** in Settings > Shaders and storage; **.asi** mods in the Mods tab beside `.dll` mods; first-start **Image look** choice between **As on console** and **PC look**; **F9 latency** and **FPS only in simple view**; Live view on the Performance tab; Game Mode shortcut on This PC.
- **Key layouts:** Indica Classic keeps its two-choice **Indica** (default) and **Modern** layout in the launcher and F10. Upstream 1.6.0's **PC standard** layout is not offered as a third choice here; PC layout files still parse for compatibility and show as **Custom**.
- **Fixes carried from upstream:** about 200 MB of memory retained per game on affected PCs without Resizable BAR; several freeze and crash causes; settings rows that had no effect now act (Water quality, Volumetrics quality, texture/density rows); save and audio fixes; plus the 1.6.1 picture fixes. These are upstream notes, not new performance or stability claims.

### IndicaFX, CandyBody and achievements

- **IndicaFX (Powered by CandyFX)** remains in the launcher and F10: it grades the finished picture before frame generation and its detail, light, colour, stability, sun-shadow and frame-generation road sections can be compared on and off in place. **CandyBody** remains available per character (Lucia and Jason), with a reset to the game's own body.
- **F10 achievements and notices are on by default in RC builds**, with opt-out through `COROQ_LAUNCHER_ACHIEVEMENTS=0` or the saved achievement and notice switches. A genuine new game now seeds achievements and skips the 60-second quiet catch-up, so its first live 100% unlock is dated and noticed correctly; existing, imported and unknown saves keep quiet sync, restarts keep the seeded state and duplicates stay silent.
- **Embedded unlock chime:** once per confirmed live unlock, after the durable bridge acknowledgement, the launcher plays the embedded MP3 asynchronously; achievement/notice opt-outs, quiet catch-up, duplicates, stale sessions and failed writes stay silent. The chime is launcher-side, plays within roughly the 0.5-second bridge poll after the engine reports the unlock, and requires the launcher to remain running. The visual notice remains independent.
- **Not carried forward:** the former movement bridge and its external script loader are removed from the build, menus, settings rows, guides, notices and credits; this is the only feature removal in 0.4.0. CandyBody, IndicaFX, Indica and Modern layouts, the six curated presets, QoL improvements, saves, backups, mods and launcher branding remain.

### TrueKeys, download-only mods and disclosures

- **External TrueKeys:** Indica does not download, bundle or install TrueKeys. If TrueKeys is in the game's folder, Indica recognizes it on the next launch; **Keyboard and mouse handled by** defaults to **TrueKeys**. Set it to **Indica** to use Indica's keyboard and mouse while TrueKeys stays on disk. TrueKeys handles keyboard, mouse and button icons; Indica keeps controllers, F9, F10 and graphics. If TrueKeys has not started within a minute, Indica takes keyboard and mouse back and says so in F10.
- **Download-only mods:** **Leonida Motels 0.8.0** and **Homestead 0.4.1** stay catalog entries, off by default and never bundled. Turning one on asks first and downloads it from its official release. Homestead is not MIT (personal play, backups and sharing links or screenshots only; do not mirror or redistribute); the optional Christmas pack is excluded. Indica never seeds Homestead settings; set **Settings > General > Controller shortcut > Off** yourself to avoid the L3 + R3 chord conflict and keep backups of Homestead saves.
- **Engine metadata:** the frozen optimized `coroq-engine.exe` and `coroq-watch.exe` bytes are unchanged from the internal 0.4.0 Alpha 1 preview and retain internal `0.4.0-alpha.1` metadata while the launcher, CLI and package report `0.4.0-rc.1` / `0.4.0 RC.1`. No new PGO profile or engine rebuild was made.
- **Unlock sound:** the embedded chime is a user-supplied 20,826-byte MP3 included unchanged at the user's direction. Its redistribution terms are unverified and **no licence is claimed for it**; a future non-prerelease public release requires clearing redistribution rights or replacing it.
- **Limits of verification:** RC1 is verified offline and statically plus synthetic self-tests. No live gameplay, game launch, live installer run, audible sound playback or update-feed validation is claimed; programs and installer carry no code certificate. Upstream 1.6.x known problems remain; 0.3.3 remains the stable release for normal play.

## About

Indica runs a game made for the Xbox Series consoles on a Windows PC, from the files of a copy you own. The engine loads
the game's x86-64 executable into its own process and runs it natively, unchanged. It implements on Windows the system
libraries the game calls, carries out the console's Direct3D 12 work with the PC's Direct3D 12, and translates the
game's shaders to DXIL.

Indica is a fork of Coroq 1.6.1 (commit `169824f2a324403f9921888d823331c2b6419e31`; canonical project: [Coroq on Radicle](https://radicle.network/nodes/iris.radicle.network/rad:z4UZCHMaBaq3yLXwHoG1q5DXVQL5U)), which is itself a fork of Kelvaroq. Coroq is Copyright (C) 2026 the Coroq contributors and is distributed under GPL-3.0-or-later.

Around the engine, the launcher prepares each game, checks the PC and keeps settings, saves and results. An overlay
controls the game while it runs, and a command line tool with a local MCP server gives scripts and AI clients the same
work, always with the player's consent.

**What Indica is not**

- **Not a game.** The repository and the packages hold nothing from any game: see the
  [asset policy](engine/docs/asset-policy.md).
- **Not a source of games.** You bring the Xbox Series version of a game you own, in a folder of your PC.
- **Not affiliated** with any console maker or game publisher.

## Highlights

| Area | What it does |
| --- | --- |
| **Engine** | Runs the game's own x86-64 code natively and implements the console's system libraries on Windows. A Direct3D 12 graphics layer, a shader translator from the console's GFX10 code to DXIL, and crash-safe, content-addressed pipeline caches. Ray tracing, DLSS, FSR and XeSS upscaling, Indica Flow (real frames drawn between two of the game's), frame generation, NVIDIA Reflex, and HDR with HDR look and Color filter controls. DLSS 5 is experimental and off by default; it is unofficial on the GeForce RTX 40 series, where it is confirmed on an RTX 4090. Series X and Series S console modes. |
| **Launcher** | A library, then a page per game: its settings, its performance, its saves and its mods (`.dll` and `.asi`), with Portable mode in Settings. Shaders prepared before play with a dedicated Shader Prep page, PC checks (Resizable BAR, memory speed, graphics timeout, storage, conflicting software), six built-in graphics presets (Series S, Series X, PS5 Pro, Ultra, Ultrawide and Ultrawide Max) and recommended settings for the graphics card, with their reasons; the first-run graphics step offers the same curated six presets. Quick Play, settings backups and rollback; the separate Settings > Controls page and redundant Control preset row are removed, the stock **Game settings > Controls > Key layout** two-segment slider has **Indica** (default) and **Modern** (saved keybind profile data and customizations are preserved; the per-device profile UI is not shown in this follow-up), and the settings sidebar removes only the bottom **Ultrawide** and **Ultrawide Max** shortcuts (presets, display controls, Guide and Reset remain); visible Safe launch and Stock graphics repair/restore controls, and a hidden QoL add-on manager with the QoL Improvements fold on the launcher's per-game Settings > System page. QoL OFF means not loaded: disabled plugins are parked outside `qol\live` in `%LOCALAPPDATA%\Indica\qol\parked`, so `qol\live` holds only enabled plugin files and ViceHook and its adapter load only when an enabled plugin needs them; Seed copy-if-absent and the enabled-row repair and reconciliation pass at startup and refresh handle only enabled rows and never re-seed or restore disabled plugin files into `qol\live`, native mods and Discord presence run only when enabled, healthy and installed, and download-on-toggle never downloads while off; `COROQ_QOL_MODS` and `COROQ_LOAD_DLLS` list only enabled entries, the 0.3.2 QoL store migrates on the next normal launch or refresh (safe or no-mods launches leave the store untouched), damaged or missing parked files fail closed, and backups and health state stay preserved. Saves copied before and after each session. In nine languages. **Indica** uses the stock Action game bindings with only these changes: Walk on Left Alt, `DpadDown = "Down, Z"` (Z is also D-pad Down for the map and character wheel while the stock Down arrow stays), `LS = "LShift, CapsLock"` and `RS = "C, CapsLock"` (Caps Lock on LS and RS forms the L3 + R3 slow-motion aim and on-foot scan chord), 40% walk speed, `RB = "Mouse1, Q"` in vehicles and boats (Q selects the next station while Mouse1 remains), and mouse enabled; **Modern** uses the unmodified stock Action game defaults; no Sprint helper, `sprint_mode` write, A, X or B overrides or other changes. A new installation uses the Indica layout without writing an overlay; existing users' overlays are not silently rewritten, with Custom shown when keys match neither layout. The launcher rail replaces the missing flame glyph with an animated Indica leaf that shows shader preparation truthfully (cold, thawing with real progress, paused/stopped frozen or ready), with localized tooltips, accessibility and reduced motion. The launcher's own identity stays the Indica leaf: `coroq-desktop.exe` executable, window and tray, launcher taskbar button, launcher shortcuts, setup, CLI programs, uninstaller and `Indica.exe`; `coroq-desktop.exe` sets an explicit taskbar AppUserModelID (`PoeticInsanity.Indica.Launcher`) so the taskbar shows the Indica title and leaf icon instead of the game shortcut identity. The GTA VI icon remains on the actual game window (`coroq-engine.exe`) and on GTA VI game shortcuts (desktop, Start menu and Steam shortcuts, embedded `game.ico` and the `%APPDATA%\Indica\shortcuts` icon cache). |
| **In game** | **F10** opens the menu: quick settings first, then graphics, display, controls, sound, the overlay and the system, from the keyboard, the mouse or a controller. **F9** shows the FPS in large figures, the time of the last frames, what limits the FPS, the VRAM and the latency; pressed again, it shows the details, with the RAM Indica uses. **F12** takes screenshots. |
| **Command line and MCP** | `coroq-cli` runs the launcher's work without its window, with text, JSON, table or CSV output and documented exit codes. `--play` runs a headless launch without a launcher window or tray. `coroq-cli mcp` is a local MCP server on standard input and output: it opens no network listener, and every change asks the player first and keeps a backup. |
| **Benchmark** | A scripted camera flies the same six zones at noon and at 22:00 on every PC. Three measures (your settings, a fixed graphics card measure, a fixed processor measure), repeated runs, comparisons and setting sweeps. Results stay on your PC. |
| **Diagnostics** | Every error starts with a code and says how to repair it (`coroq-cli explain <code>`). The crash card names the module at fault, and a diagnostics report is a ZIP that stays on your PC until you share it. |

<p align="center">
  <img src="docs/assets/screens/launcher.png" width="820" alt="The launcher, on its Library page">
</p>

<p align="center">
  <img src="docs/assets/screens/f10.png" width="820" alt="The in-game menu, on its Quick settings page">
</p>

<p align="center">
  <img src="docs/assets/screens/f9-advanced.png" width="492" alt="The performance panel, advanced view">
  <img src="docs/assets/screens/f9.png" width="326" alt="The performance panel, simple view">
</p>

<p align="center">
  <sub>These screenshots are from Indica 0.3.0. The games, backdrops and figures in these pictures are samples.</sub>
</p>

What each version changes is in the [release notes](launcher/RELEASE_NOTES.md), with the measured figures and the
hardware they come from. The [changelog](CHANGELOG.md) adds the technical detail.

## Requirements

| | Minimum |
| --- | --- |
| **Game** | The Xbox Series version of a game you own, in a folder of this PC. |
| **Windows** | Windows 10 21H2 (build 19044) or later, or Windows 11, 64-bit. |
| **Processor** | x86-64 with AVX2 (x86-64-v3). 6 cores or more are recommended. |
| **Memory** | 16 GB of RAM is recommended. A game asks for about 34 GB, RAM and paging file together: leave the paging file managed by Windows. |
| **Graphics card** | Direct3D 12 with Shader Model 6.6 and enhanced barriers: NVIDIA GeForce GTX 10 series, AMD Radeon RX 5000 series, Intel Arc, or newer. The mesh shaders of the GTX 10 and RX 5000 are emulated, and ray tracing stays off on them. 8 GB of VRAM or more is recommended. |

The launcher checks all of this on its first start, then in **Settings › This PC**, and says what is missing.

Indica is developed on GeForce RTX cards. Its maintainers have not played on a real AMD Radeon or Intel Arc card yet: if
you have one, [tell us how it runs](#help-and-community).

## Install

**Stable, recommended for normal play - Indica 0.3.3 (26 December 2026, Coroq 1.5.1):**

1. Download [**`IndicaSetup.exe`**](https://github.com/PoeticInsanity/Indica/releases/latest/download/IndicaSetup.exe),
   the installer of the [latest stable version](https://github.com/PoeticInsanity/Indica/releases/latest).
2. Run it. Indica's programs are not code-signed, so Windows SmartScreen may ask for confirmation: **More info > Run
   anyway**. Some Windows 11 PCs also have **Smart App Control** on, which blocks them and allows no exception: Indica
   only runs there with this protection turned off (**Windows Security > App & browser control > Smart App Control
   settings**).
3. In the launcher, add the folder of your game, apply the recommended settings and press **Play**.

**Without an installer:** the same stable version is in
[`Indica-windows-x64.zip`](https://github.com/PoeticInsanity/Indica/releases/latest/download/Indica-windows-x64.zip).
Extract the whole archive into a folder of its own, for example `C:\Games\Indica`, and start `Indica.exe`. Keep the folder
complete: the engine is in `native\`, next to `Indica.exe`.

**Optional prerelease - Indica Classic 0.4.0 RC1 (not stable):**

1. Download [`IndicaSetup.exe`](https://github.com/PoeticInsanity/Indica/releases/download/v0.4.0-rc.1/IndicaSetup.exe)
   or the portable [`Indica-windows-x64.zip`](https://github.com/PoeticInsanity/Indica/releases/download/v0.4.0-rc.1/Indica-windows-x64.zip)
   from the [v0.4.0-rc.1 prerelease](https://github.com/PoeticInsanity/Indica/releases/tag/v0.4.0-rc.1) or the
   [GTAHub mirror](https://git.gtahub.st/PoeticInsanity/Indica/releases/tag/v0.4.0-rc.1), and compare its SHA-256 with
   `SHA256SUMS-release.txt` on that release.
2. Run `IndicaSetup.exe` (**unsigned**: SmartScreen **More info > Run anyway**; Smart App Control blocks it with no
   exception), or extract the whole archive (top folder `Indica-0.4.0-rc.1`) into its own folder and start `Indica.exe`.
3. Back up `%APPDATA%\Indica` and `%LOCALAPPDATA%\Indica` before testing a prerelease. RC1 is not offered by the signed
   stable update feed and no RC update feed is published for it; to return to stable, install 0.3.3 from its release page.
   See [What's New](#whats-new-in-indica-classic-040-rc1) and the [release notes](launcher/RELEASE_NOTES.md) for limits and
   disclosures.

Release downloads are also mirrored on [GTAHub](https://git.gtahub.st/PoeticInsanity/Indica/releases).

Indica keeps its settings, logs and reports in `%APPDATA%\Indica`, and its saves, shader caches and mods in
`%LOCALAPPDATA%\Indica`.

Indica uses `%APPDATA%\Indica` and `%LOCALAPPDATA%\Indica`. Existing Coroq, Kelvaroq or VODKA folders are left untouched;
Indica never scans for them or offers their saves automatically, and Indica data already in its own folders stays in
place. To bring over a Coroq `data` folder you selected yourself, use the optional explicit opt-in **Bring Coroq data
over…** action in setup or the Profiles pane (validated saves and storage only, into a new profile with a settings backup
first; no live cross-version compatibility is verified; other Coroq-lineage variants are unknown and unsupported), or
follow [Manual migration from Coroq](docs/manual-migration.md) to copy settings and files yourself.

## Updates

Indica 0.3.3 remains the current public stable release on Coroq 1.5.1, available on GitHub Releases, mirrored on GTAHub
and offered through the signed stable update feed (`indica-update-stable`). Indica 0.3.2 remains available and is
superseded by 0.3.3; Indica 0.3.1 remains available and is superseded, and Indica 0.3.0 remains the previous stable
release. Indica Classic 0.4.0 RC1 is an optional public prerelease on Coroq 1.6.1; no update feed carries it.

Indica updates itself from its own signed Indica update feed (`indica-update-rc` for prereleases, `indica-update-stable`
for stable releases). The launcher verifies the Ed25519 signature, channel, version and payload SHA-256/size before it
stages an update and installs it when you restart the launcher. It never takes updates from Coroq or other upstream
repositories. In **Settings > Updates**, **New versions** can also be set to **Only tell me** or **Do not check**,
**Channel** selects Stable or RC, and **Go back** returns to the previous version kept on this PC. Your saves, settings
and prepared shaders stay. A stable build defaults to the stable channel; a prerelease build defaults to the RC channel,
and an explicit channel choice is kept. **No RC update feed is published for 0.4.0 RC1**, so RC1 is a manual download from
its release page; the stable channel remains on 0.3.3. Historical 0.3.0 prerelease migration notes and the full update
rules are in [`docs/releases.md`](docs/releases.md).

## Build from source

The source is on the `main` branch. These commands download about 50 MB and leave out `bin/`, a prebuilt package that a
build does not need:

```bash
git clone --single-branch --branch main --filter=blob:none --sparse https://github.com/PoeticInsanity/Indica.git
cd Indica
git sparse-checkout set .gitea benchmarks docs engine launcher
```

To have everything, `bin/` and its history included, several hundred megabytes:

```bash
git clone --single-branch --branch main https://github.com/PoeticInsanity/Indica.git
```

The files of each version are attached to its [release](https://github.com/PoeticInsanity/Indica/releases), and mirrored on
[GTAHub](https://git.gtahub.st/PoeticInsanity/Indica/releases). One of them, `nvngx_dlssnr.dll` (DLSS 5), is larger than
GitHub accepts in a repository: the release packages (installer, payload and portable zip) include it, and a build from
source must take it from the release and put it in `bin/native/streamline/`.

Indica's signed update feeds use the separate `indica-update-stable` and `indica-update-rc` branches, which hold only
`latest.json` and no source code; `--single-branch` leaves them out. The files to download are on the
[Releases page](https://github.com/PoeticInsanity/Indica/releases), and [Releases and updates](docs/releases.md) has the
details.

### Tools

- **Windows 10 or 11, x64.**
- **Visual Studio 2022 Build Tools** with *Desktop development with C++*: MSVC v143 and a Windows 10/11 SDK. The SDK
  provides `rc.exe` and `fxc.exe` for the launcher and `dxc.exe` for the engine (set `DXC` to use another `dxc.exe`;
  without one, the engine takes the compiled shaders kept in the tree).
- **rustup.** The engine pins Rust 1.98.1 in [`engine/rust-toolchain.toml`](engine/rust-toolchain.toml); rustup
  installs it on the first build. The launcher builds with stable Rust 1.88 or later.
- **Python 3.11 or later** on `PATH`. The launcher's [`build.rs`](launcher/build.rs) runs
  [`scripts/build_desktop.py`](launcher/scripts/build_desktop.py), which builds the desktop app, and the same with its
  [self-tests](CONTRIBUTING.md#launcher-self-tests).
- **.NET Framework 4.8**, part of Windows. The WPF desktop app is compiled by its C# compiler,
  `%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe` (C# 5); no .NET SDK is needed.
- **Git for Windows**, whose Git Bash runs the shell scripts.

### Engine

```powershell
cd engine
cargo build --locked --release -p coroq-engine --bin coroq-engine --bin coroq-watch
```

The programs land in `engine\target\release\`.

While you work on the engine, `--profile quick` in place of `--release` builds and tests it in much less time, in
`engine\target\quick\`. The programs it makes are slower: never use them for a release or a benchmark.

Release engines are built with profile-guided optimization: `bash pgo/build.sh`, from `engine\`, builds them with the
profile in [`engine/pgo/coroq.profdata`](engine/pgo) and puts them in `engine\target\x86_64-pc-windows-msvc\release\`.
A profile only fits the code it was recorded on: [`engine/pgo/README.md`](engine/pgo/README.md) explains how to record
it again and which LLVM tools it needs. Indica Classic 0.4.0 RC1 (the current public prerelease) uses the frozen verified optimized `coroq-engine.exe` (SHA-256 `74249e84e809ce2e06bd271b931583940d5175efd4e39e86c7115096c1384844`) and `coroq-watch.exe` (SHA-256 `c968d2b0c67703379e523ae1d5da49d6edb5bfdf46728b087b5f0a2e29c06768`) from the internal 0.4.0 Alpha 1 preview, with no new PGO profile or engine rebuild for RC1. The tree carries that Alpha 1 profile (`engine/pgo/coroq.profdata`, 21,575,216 bytes, SHA-256 `f7a4226e527d7367131736a3d3fe659334484581d6c344dde8d92212f25717d2`); the frozen engine and watch keep internal `0.4.0-alpha.1` metadata while the launcher, CLI and package report `0.4.0-rc.1` / `0.4.0 RC.1`. Indica 0.3.3 remains the current public stable release (released 26 December 2026) and is
built with a **fresh-profile PGO engine** on the complete Coroq 1.5.1 base; it follows Indica 0.3.2, which remains available
and is superseded by 0.3.3. A fresh profile `engine/pgo/coroq.profdata` (17,813,536 bytes, SHA-256
`1ec5af7148154a369948b2273bdd39bc6eb96987ce54aee656f25573dd863f04`) was captured on two fresh routes (six-zone reference
route: 9,417 functions; five-zone varied-weather route: 8,513 functions; 47,042 functions in coverage, 9,512 ran,
`error_count=0`). The strict gate passed with 0 functions without profile data, 0 mismatches, the documented
`COROQ_PGO_MAX_FUNCTION_KB=1280` override, freshness passed, size guard passed and exit 0; the optimized `coroq-engine.exe`
is 50,143,232 bytes (47.8 MiB, `.text` 32.58 MiB, 84,024 unwind entries, largest function 634.4 KiB), SHA-256
`8d035a4fec229a36f703ef191d9e441eda50fa32785007711bdbdd60df8f06e3`; `coroq-watch.exe` 233,984 bytes, SHA-256
`c46d8cfad89eb98ce571afb5449d31f512489e58396750850ba93fe51a8c9e41`; `PGO-REPORT.txt` 1,042 bytes, SHA-256
`b0842e8f9e4d5467ba4a10f0e2dedaf323f1398e41834b91b1754912a6936d90`. The frozen T1905 upload-ready 0.3.3 candidate PGO record
(profile reuse, `0b502b9c…`, `5ae44f44…`, `280a5dc7…`) is frozen-candidate history/evidence only, not this release. No live
gameplay, installer or update-feed validation is claimed for this release. See
[PGO evaluation (0.3.3)](docs/releases.md#pgo-evaluation-033) (0.3.3 release record and frozen T1905 history) and the historical
0.3.2/0.3.1/0.3.0 records in [PGO evaluation (0.3.2)](docs/releases.md#pgo-evaluation-032),
[PGO evaluation (0.3.1)](docs/releases.md#pgo-evaluation-031) and
[PGO evaluation (stable)](docs/releases.md#pgo-evaluation-stable).

The previous 0.3.2 record remains historical: Indica 0.3.2 is a hotfix on Coroq 1.5.1 that reuses the unchanged 0.3.1
profile recorded on frozen engine code `13e12842` (17,768,608 bytes, SHA-256
`64d1e3eff139d6fa2dea35e678e95555cd50b4d91c2464f99b6a43e2d3c38ba8`) with no recapture. Under Option A, the engine
workspace and crate package metadata stay `0.3.1` solely for PGO profile symbol compatibility (`engine/Cargo.toml` and
`engine/Cargo.lock` are byte-identical to the 0.3.1 baseline), while the engine's user-visible display and version
resource are `0.3.2` (PE resource `0.3.2`); the launcher, CLI, installer and setup are `0.3.2`. The 0.3.2
existing-profile rebuild passed the gate (`COROQ_PGO_MAX_MISSING=0`, `COROQ_PGO_MAX_MISMATCH=0`, and the documented
`COROQ_PGO_MAX_FUNCTION_KB=1280` override after the original default-1024 KiB refusal at 1066.2 KiB): 0 functions
without profile data (limit 0), 0 mismatched (limit 0), freshness gate passed, `.text` 31.06 MiB to 31.06 MiB
(+0.0%), largest function 1066.2 KiB and size guard passed. Shipped 0.3.2 binaries are new hashes: `coroq-engine.exe`
48,416,256 bytes, SHA-256
`7c6429ce0bcda856b497e7e8a8509b6fc4995c06486cbe449d4d91fbcf5af01c`; `coroq-watch.exe` 233,984 bytes, SHA-256
`33c34d8049e19024b0784c352a9d0fea7d48b21dc39bbbc777c9f52445994e58`; `PGO-REPORT.txt` 1,143 bytes, SHA-256
`9d002815411fae2e69025bf2a7fae4e690aad7e23259ceebd87230c52ca08f0e`. The complete record is in
[PGO evaluation (0.3.2)](docs/releases.md#pgo-evaluation-032); the 0.3.1 profile capture and gate remain unchanged in
[PGO evaluation (0.3.1)](docs/releases.md#pgo-evaluation-031), and the Indica 0.3.0 record remains in
[PGO evaluation (stable)](docs/releases.md#pgo-evaluation-stable).

### Launcher

```powershell
cd launcher
cargo build --locked --release
```

The programs land in `launcher\target\release\`.

### Run your build

Extract a release package, then replace its programs with yours:

| Build output | In the package |
| --- | --- |
| `engine\target\release\coroq-engine.exe` | `native\coroq-engine.exe` |
| `engine\target\release\coroq-watch.exe` | `native\coroq-watch.exe` |
| `launcher\target\release\coroq-launcher.exe` | `Indica.exe` |
| `launcher\target\release\coroq-cli.exe` | `coroq-cli.exe` |
| `launcher\target\release\coroq-desktop.exe` | `coroq-desktop.exe` |
| `launcher\target\release\coroq-nvprofile.exe` | `coroq-nvprofile.exe` |
| `launcher\target\release\coroq_simd.dll` | same name |

[`launcher/scripts/package_windows.py`](launcher/scripts/package_windows.py) assembles and tests the complete portable
package. It needs the engine's release folder and pinned third-party runtime files that are not in this repository; run
it with `--help` for its options.

## Repository layout

| Path | Contents |
| --- | --- |
| [`engine/`](engine) | The engine, a Rust workspace. |
| [`engine/apps/coroq-engine/`](engine/apps/coroq-engine) | `coroq-engine.exe` and its `coroq-watch.exe` helper. |
| [`engine/crates/`](engine/crates) | Loader, system libraries (`coroq-hle`), graphics (`coroq-gpu`), shader translators, console formats, caches and title support (`coroq-game`). |
| [`engine/shaders/`](engine/shaders) | Replacement shaders: HLSL sources and their compiled DXIL. |
| [`engine/pgo/`](engine/pgo) | The profile-guided release build and its profile. |
| [`engine/third-party/`](engine/third-party) | Vendored C libraries, unmodified. |
| [`launcher/`](launcher) | The launcher, a Rust workspace with the WPF desktop app. |
| [`launcher/src/`](launcher/src) | `Indica.exe`, `coroq-cli` and its MCP server (`mcp/`), the desktop app in C# (`launcher/`) and Indica Setup (`setup/`). |
| [`launcher/installer/`](launcher/installer) | The Windows installer (Inno Setup). |
| [`launcher/scripts/`](launcher/scripts) | Build, packaging and shipped-text checks. |
| [`launcher/docs/`](launcher/docs) | The user documentation, in English and French. |
| [`launcher/research/`](launcher/research) | Python reference models of the game's startup path. |
| [`bin/`](bin) | A prebuilt portable package and the third-party runtime files it ships. |
| [`benchmarks/`](benchmarks) | Anonymized benchmark results shared by testers, one JSON file per release, and their schema. |
| [`docs/`](docs) | How releases and updates work, manual migration from Coroq, and the images of this page. |
| [`.gitea/`](.gitea) | Issue forms and the pull request template. |

## Documentation

| Topic | Page |
| --- | --- |
| Getting started | [Overview](launcher/docs/overview.md) · [Recommended settings](launcher/docs/recommendations.md) · [Settings files](launcher/docs/settings.md) · [NVIDIA profile and Repair](launcher/docs/nvidia-profile.md) |
| In game | [In-game menu (F10)](launcher/docs/f10-menu.md) · [Quick settings](launcher/docs/f10-quick.md) · [Graphics](launcher/docs/f10-graphics.md) · [Display](launcher/docs/f10-display.md) · [Controls](launcher/docs/f10-controls.md) · [Sound](launcher/docs/f10-sound.md) · [Overlay](launcher/docs/f10-overlay.md) · [System](launcher/docs/f10-system.md) |
| Mods | [Mods guide](launcher/docs/mods.md) · [Writing a script hook](launcher/docs/script-hooks.md) |
| Measure | [Benchmark and results](launcher/docs/benchmark.md) |
| Automation | [coroq-cli](launcher/docs/cli.md) · [MCP server](launcher/docs/mcp.md) |
| Help | [Troubleshooting](launcher/docs/troubleshooting.md) · [Logs and crash reports](launcher/docs/crash-reports.md) |
| Engine | [Asset policy](engine/docs/asset-policy.md) · [Profile-guided build](engine/pgo/README.md) |
| Project | [Contributing](CONTRIBUTING.md) · [Governance](GOVERNANCE.md) · [Releases and updates](docs/releases.md) |

Every page of `launcher/docs/` also exists in French (`*.fr.md`). The documentation ships with the package, in `docs\`.

## Contributing

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) takes you from a fork to a pull request against `main` in
six steps; a maintainer then takes the accepted change into the next version. [GOVERNANCE.md](GOVERNANCE.md) says how
decisions are made. Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Security

Do not report a vulnerability in a public issue. [SECURITY.md](SECURITY.md) explains how to report one in private, and
which versions get fixes.

## Credits, provenance and experimental beta

Indica is the custom experience and integration; Indica does not claim upstream, ported or
adapted features as its own inventions. Original creators are credited in the About page,
`engine/NOTICE`, `launcher/NOTICE`, the distributed package notices and source headers.

- **Coroq and contributors** (GPL-3.0-or-later; a fork of Kelvaroq) provide the base engine
  and launcher. This RC.1 build corresponds to Coroq 1.6.1
  (`169824f2a324403f9921888d823331c2b6419e31`); all upstream credits, the section 7(e) terms
  and prior notices are preserved.
- **Candy** (Candy project, source stand `be98f993ba31daf14b76654d35b8aee0ebde0852`):
  selective IndicaFX port of Candy's pre-FG processing and F10 controls, CandyBody,
  road/frame-generation detail, smooth-lamp shadow fixes, F11
  DLSS 5 toggle, NR tuning defaults and local benchmark tooling. Candy's own NOTICE/licences
  remain the reference for its contributors and lineage (including LMB / larp-more-better
  and Beer by Foxhound where Candy credits them).
- **LMB / larp-more-better v0.8.1 and Beer by Foxhound**: raw-reflection lineage for the
  Ray Reconstruction paint/glass paths (as credited in Candy and retained headers). The
  LMB 60-second achievement quiet sync is a **behavior reference only**; no LMB code is
  included, and the implementation is original Indica code.
- **Darner** (`https://github.com/tyr0nsur/Darner`; tag `v2026.12.26.01`, commit
  `152ae6a23800b91e039241df7e32b7eddcfc1a79`; GPL-3.0-or-later; TrustNo1, readmet3xt-lab,
  Marvisak, fxceless, avatarmanz, codec-d, DexNom, Belobug and the Darner contributors):
  direct source of the selective specular motion-vector port for DLSS Ray Reconstruction
  (`rr/motion.rs`, `rr/objects.rs`, `rr.rs`/`dlss.rs` wiring and the `rr_motion.hlsl` /
  `rr_objects.hlsl` shaders), the optional behind-glass reflector depth guide (upstream
  `rr/glass.rs` / `shaders/rr_glass.hlsl` companion in Indica's `rr/glass.rs` /
  `rr/glass.hlsl`), the optional raw-reflection energy reweighting (upstream `rr/energy.rs`
  / `shaders/rr_energy.hlsl`, covered in Indica's `rr/paint.rs` / `rr/paint.hlsl`) and the
  optional water own-ray raw resolve (upstream `rr/own.rs` / `shaders/rr_own.hlsl`,
  Indica's `rr/own.rs` / `rr/rr_own.hlsl`). All are opt-in and off by default through
  `COROQ_RR_SPECULAR_MV=1`, `COROQ_RR_ENERGY=1` and `COROQ_RR_OWN=1` (energy/own also need
  the raw reflection blend). Adapted to Indica's camera/guide/NGX conventions; Darner's own
  notice and lineage are preserved in the source headers and notices.
- **VODKA / Vodka Continued** (`https://git.gtahub.st/ClemEsBot1/vodka-continued`;
  ClemEsBot1 and contributors; GPL-3.0-or-later): lamp shadow filtering, reflection
  overflows and Bionov's noise cycle, plus the Vodka Continued 1.1.2 shaders/smooth
  adaptation credited in retained source comments. **larp-frontier** and other projects
  in the notices retain their upstream contributions as recorded in source headers/NOTICE.
- **VIctory Suspect 2.0.0** and larp-more-better/larp-frontier: audited achievement catalog
  metadata and attribution retained in the in-app achievements credits/notices.

Not included in this build: Candy keyboard/prompt changes (including the ActionScript
PromptLayers movie) are deferred for later TrueKeys evaluation and existing Indica prompt
assets, layer behavior and bindings are retained; the former movement bridge and its
external script loader are absent from this build; the external BCPack table fetch helper
is not used and no outside downloads are performed. Indica Classic 0.4.0 RC1 is a public
prerelease on the Coroq 1.6.1 base with the frozen optimized engine and watch from the
internal 0.4.0 Alpha 1 preview (no new PGO profile or engine rebuild for RC1). The frozen
engine and watch binaries retain internal `0.4.0-alpha.1` metadata while the launcher,
CLI and package report `0.4.0-rc.1` / `0.4.0 RC.1`. The unlock sound is a user-supplied
MP3 embedded unchanged in `coroq-desktop.exe`; its redistribution terms are unverified
and no licence is claimed for it, and a future non-prerelease public release requires
clearing redistribution rights or replacing it. Sound playback is launcher-side after the
engine report and requires the launcher to stay running. Verification is offline/static
plus synthetic self-tests only; no live gameplay, live installer, audio output or
update-feed validation is claimed.

## License

Indica is free software, licensed under the **GNU General Public License v3.0 or later**: see [LICENSE](LICENSE).

Indica is derived from Coroq 1.6.1 (commit `169824f2a324403f9921888d823331c2b6419e31`; Copyright (C) 2026 the Coroq contributors, GPL-3.0-or-later; canonical project
https://radicle.network/nodes/iris.radicle.network/rad:z4UZCHMaBaq3yLXwHoG1q5DXVQL5U), itself a fork of Kelvaroq. The upstream copyright, licence and
trademark notices are preserved in `engine/NOTICE`, `launcher/NOTICE` and the `THIRD_PARTY.md` files.

- Parts of Indica are derived from other free software projects, listed with their authors and licenses in
  [`engine/NOTICE`](engine/NOTICE) and [`launcher/NOTICE`](launcher/NOTICE). Where a part comes from a
  GPL-3.0-only project, builds that contain it are distributed under GPL-3.0.
- Third-party components keep their own licenses: see `THIRD_PARTY.md` and `licenses/` in [`engine/`](engine/THIRD_PARTY.md),
  [`launcher/`](launcher/THIRD_PARTY.md) and [`bin/`](bin/THIRD_PARTY.md).
- [`launcher/research/`](launcher/research) is licensed under GPL-2.0-or-later ([its LICENSE](launcher/research/LICENSE)).
- The BCPack format tables in `engine/crates/coroq-formats/src/bcpack-tables.bin` are not covered by the repository's
  license: see the [asset policy](engine/docs/asset-policy.md#the-one-exception).

**Trademarks.** The GPL-3.0 grants no rights to the Indica name, logo or visual identity. The upstream Coroq name,
logo and visual identity remain subject to their own additional terms under GPL-3.0 section 7(e), in `NOTICE`. Xbox and
Xbox Series are trademarks of the Microsoft group of companies; other names are trademarks of their owners. Indica is an
independent fork, not affiliated with or endorsed by them.

## Help and community

- **A bug or an idea:** look at [Troubleshooting](launcher/docs/troubleshooting.md) first, then
  [fill in a form](https://github.com/PoeticInsanity/Indica/issues/new/choose). You need a GitHub account.
- **GTAHub mirror:** [PoeticInsanity/Indica](https://git.gtahub.st/PoeticInsanity/Indica) releases the same versioned files.
- **Upstream project:** Coroq 1.6.1 (commit `169824f2a324403f9921888d823331c2b6419e31`; Copyright (C) 2026 the Coroq contributors, GPL-3.0-or-later), canonical Radicle
  project https://radicle.network/nodes/iris.radicle.network/rad:z4UZCHMaBaq3yLXwHoG1q5DXVQL5U.
- **Indica:** an independent Indica-branded fork; Indica is not affiliated with or endorsed by the Coroq project, console
  makers or game publishers.
