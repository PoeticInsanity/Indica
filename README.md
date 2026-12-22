# Indica

Private-use Indica build: a patched, VODKA-based compatibility layer and Purple Haze launcher for a game copy you supply, maintained by **PoeticInsanity**. Indica is an unlisted personal project for its owner and authorized friends; it is not an official upstream release and is not affiliated with the game's developer or publisher.

This repository and its release payloads contain **no original game files, game code, assets, saves, caches, logs, trainer state, SDK binaries, or secrets**. Use it only with your own legally obtained copy of the Xbox Series title.

- Upstream base: **VODKA v0.9.0-rc.4** by **skuza** - <https://github.com/skuza-oss/vodka/releases/tag/v0.9.0-rc.4>
- Indica repository: <https://github.com/PoeticInsanity/Indica> (public but unlisted; releases are delivered through the signed feed described below)
- License: **GPL-3.0-or-later** (see [LICENSE](LICENSE)); upstream and third-party notices are listed under [Credits and licenses](#credits-and-licenses)

## Status: 0.2.0-exp.4 experimental

**[Indica 0.1.2](https://github.com/PoeticInsanity/Indica/releases/tag/v0.1.2) is the current stable release.** Raw Reflections, Light and Raw Sun are inactive in that release.

**0.2.0-exp.4** is in development on **VODKA v0.9.0-rc.4**. It adds the reproducible **Ultra** graphics recipe from the frozen owner reference and a signed **All releases** chooser for stable, RC and experimental builds. Raw Reflections remains under gameplay evaluation and is **inactive in exp.4**: saved Raw requests fall back to Stock. Light and Raw Sun are inactive, and unverified CPU placement, title-priority and translator-thread overrides stay Auto.

### What Indica contributes

**PoeticInsanity** directs development and tests Indica in gameplay, with [AI assistance](#ai-assisted-development) across implementation, review and documentation. The 0.2.0 work builds on [VODKA's rc.4 runtime](https://github.com/skuza-oss/vodka/releases/tag/v0.9.0-rc.4) and [LMB v0.8.0](https://github.com/larp-more-better/larp-more-better/tree/v0.8.0), which credits **Beer** for the original raw reflection work.

- **Raw Reflections integration:** Indica adapts LMB's Hooks mode to VODKA so a frame with missing reflection data can use Stock filtering. Indica also tracks late ray data, prevents a failed frame's data from being reused by a later frame, and records optional timing diagnostics.
- **Controls:** Indica adds Classic, Modern and Custom keyboard/mouse schemes. In 0.2.0, the launcher checks aircraft bindings against the selected performance overlay key and warns about built-in shortcut conflicts without rewriting existing bindings.
- **Launcher and updates:** Indica provides the Purple Haze interface, Steam and desktop shortcuts, signed update notifications with backups and rollback, and an explicit signed cross-channel release chooser.

### What we're working on

- **Reflection quality:** Check chrome, mirrors, water and glass in motion. We're reviewing [LMB v0.8.1's changes](https://github.com/larp-more-better/larp-more-better/releases/tag/v0.8.1) to when it captures rays and how it handles shared GPU resources. Those changes are under evaluation, not part of exp.4.
- **Frame pacing:** Compare Stock and Raw on the same rainy driving route. Track slow frames and check whether missing ray data or a switch back to Stock coincides with visible stutter.
- **Memory use:** Compare a fresh launch with starting a new game after a long drive. Check whether memory use settles once the new scene has loaded.

Gameplay validation on the integrated rc.4 build is still pending. We haven't established a performance gain or confirmed a memory leak.

### Features in 0.2.0-exp.4

- The full upstream VODKA v0.9.0-rc.4 runtime, including its frame pacing, ray-reconstruction, shader-pack guard, and CPU scheduling changes.
- A versioned exp.4 feature policy applied before settings are consumed in launcher Play, quick-play, Steam launch, shader preparation, runtime startup and direct runtime launch. Unavailable Raw, Light, Raw Sun and unverified scheduling controls stay visible, preserve saved preferences, log why they were ignored, and run Stock/Off/Auto without arming hooks, dispatch or cache identity. Raw Reflections is blocked in exp.4 because the matched gameplay acceptance is incomplete; keep exp.3 separately for that investigation.
- The **Ultra** preset (`quality` internal id) applies the frozen 85-value settings.ini recipe plus Series X, DLSS K, hardware ray tracing, 16x anisotropic filtering, async compute on and the frame-generation unlocker off on NVIDIA RTX. Frame generation stays independently adjustable; switching tiers removes or restores only Ultra-owned values still at preset values, keeps manual edits and supports Undo. Unsupported GPUs get the supported upscaler/RT/Reflex fallback with an explicit note and are not shown as the exact Ultra recipe.
- The experimental Raw Reflections backend source for the five Raw RR programs remains present (separate Raw/stock cache keys, opt-in diagnostics) but inactive in this build.
- Indica's Purple Haze launcher theme, leaf brand art, localized controls, custom About/Version views, Classic keybinding defaults, and F4-only Kerosene/console setup (`console_key=none`, `reload_key=none` in `ViceHook.ini`).
- Classic, Modern, and Custom keyboard/mouse schemes. **Classic** is the default and follows the GTA V keyboard layout, including separate keyboard flight controls.
- Steam integration: add or remove an Indica entry in Steam, create or remove the quick-play desktop shortcut, and optionally close a running Steam client before Play. GTA VI grid artwork is no longer embedded in the launcher: adding the shortcut downloads the exact pinned artwork from the immutable `v0.2.0-exp.4` tag location on demand, caches it locally, never overwrites existing custom Steam artwork, and reports whether artwork was installed, existing art was kept, or artwork was skipped. Artwork downloads share a bounded 20-second budget and stop after a network failure, so offline or slow connections still create the shortcut promptly.
- An NVIDIA shader-heap profile setting the driver to **2048 MiB** (`0x80000000`), with a one-click Apply in **System -> Health**.
- The Indica RR per-mode preset rule: auto **E** for DLAA / Ultra Quality / Quality / Balanced and auto **F** for Performance / Ultra Performance. The launcher strips `LARP_RR_PRESET` so this rule applies.
- `LARP_SECONDARY_MIP_BIAS=1` forced by the launcher on Play to keep the Indica look.
- RR hit-distance snapshot and camera view guides for GI High, with the launcher's opt-in slow-submit stage timing.
- Optional Indica experiment toggles, all off or stock by default (see below).
- Spotify Radio plugin support through the optional `spotifyMod` toggle.
- Optional third-party add-ons (Kerosene 0.14.1-alpha, ViceHook and Spotify Radio) are supported by the launcher and can be placed in `mods\`; they are not bundled in the lightweight installer. No personal trainer settings, state, or restore point are bundled in any release package.
- Signed private per-channel update feeds with channel-scoped Notify update UI, plus a **signed multi-release catalog** (`feed-releases/releases.json`) and **All releases** chooser that can explicitly install stable, RC or experimental releases, change channel or downgrade. Installed entries are disabled; prerequisites, downgrades and the v0.1.2 picker-loss warning are confirmed before staging. The apply helper records a managed-file inventory, retires stale managed files with backup/rollback, and keeps user data untouched.

## Launcher toggles

The launcher forwards these opt-in settings to the runtime. Defaults stay at stock upstream behavior unless noted. All diagnostic toggles are off by default and add no logging while off.

| Launcher setting | Runtime effect | Default |
| --- | --- | --- |
| Diagnostics (`diagEnabled`) | Sets `LARP_INDICA_DIAG=1` and writes a frame CSV to `logs/indica-frames-<timestamp>.csv` plus an on-exit summary | Off |
| Slow submit timing (`slowSubmit`) | Sets `LARP_SLOW_SUBMIT_MS=10` for Play so submissions taking 10 ms or more log a per-stage breakdown | Off |
| 16x anisotropic filtering (`aniso16`) | Sets `LARP_ANISO_16=1` (optional visual change; needs a pipeline prepare). The Ultra preset turns it on; other presets leave it off. | Off |
| Ray Reconstruction denoiser (`rrDenoiser`) | **Unavailable in this build.** `Stock` keeps Indica native filtering. Saved `Raw Reflections` or `Light` requests are preserved but ignored: effective mode is Stock, no Raw hooks are armed and no Raw-only cache entries are prepared. | Stock |
| Raw Sun Shadow Reconstruction (`sunRr`) | **Unavailable in this build.** Saved preferences are preserved but ignored; `LARP_SUN_RR` is removed on Play/shaders and forced off in the runtime. | Off |
| CPU placement (`cpuPlacement`) | **Unavailable in this build.** Saved `X3D CCD` / `Generic` requests are preserved but ignored; effective value is Auto and `LARP_THIN_CORES` is removed/ignored. | Auto (unset) |
| List translator priority (`listPriority`) | **Unavailable in this build.** Saved `On` / `Legacy` requests are preserved but ignored; effective value is Auto and `LARP_TITLE_PRIORITY_MAX` is removed/ignored. | Auto (unset) |
| Translator threads (`translatorThreads`) | **Unavailable in this build.** Saved `4`, `6`, or `8` requests are preserved but ignored; effective value is Auto and `LARP_THIN_THREADS` is removed/ignored. | Auto (unset) |
| Spotify Radio (`spotifyMod`) | Renames the parked `mods/vi_radio.asi.off` plugin to `mods/vi_radio.asi` for Play and parks it again when off | Off |

Notes:

- The feature policy (`indica-exp.4-feature-policy-v1`) is logged in the runtime startup and the launcher session header. Ignored saved requests are logged with their saved and effective values; the saved values stay in `launcher-config.json` for a later build that enables the feature.
- `rrDenoiser=raw` and `LARP_RR_RAW` / `LARP_RR_RAW_TITLE` are blocked in exp.4: direct runtime environment values and old profiles resolve to Stock before hooks arm, while Raw/Stock cache identity remains distinct for the preserved backend. `LARP_RR_DENOISER=light` and `LARP_SUN_RR` stay runtime-only and inactive; saved values never modify Stock tuning or invalidate Stock caches. `LARP_PANEL_KEY` and other runtime-only launcher switches remain cache-neutral.
- `listPriority=on` (`LARP_TITLE_PRIORITY_MAX`), `cpuPlacement=x3d` (`LARP_THIN_CORES`) and `translatorThreads` (`LARP_THIN_THREADS`) are forced to Auto in exp.4 even when inherited from the environment or a CLI/direct launch; the runtime logs why and ignores them. They remain available in exp.3 for local A/B work only.
- The NVIDIA shader-heap fix is applied from **System -> Health**. It is a set-and-forget per-user driver profile for the game executable and can be re-applied from the same screen.
- The optional Spotify Radio plugin is `c4k3ss/GTA-VI-Spotify-Radio` v0.3.3 (`vi_radio.asi`, MIT). It is not included in the base payload; when you add it, keep it parked as `mods/vi_radio.asi.off` so the launcher owns it. Its `vi_radio.toml` should keep `auto_update = false`, `auto_update_rc = false`, and `controller_skip = false` so no extra controller binding is introduced.
- When Diagnostics is enabled, `logs/launcher.log` also records an `Indica session:` header line with the active launcher version, update channel, profile, data folder, display/RT/DLSS values, and toggle states for that Play session.
- `LARP_RR_PRESET` is stripped by the Indica launcher so the RR auto E/F preset applies.

## Updates

Indica uses its own **Ed25519-signed** update feeds instead of VODKA's upstream updater. The public/unlisted repository hosts per-channel feed branches and a multi-release catalog branch:

- `feed-stable` - stable builds such as `0.1.2` (launcher built with `INDICA_UPDATE_CHANNEL=stable`, the default)
- `feed-experimental` - prerelease builds such as `0.2.0-exp.4` (launcher built with `INDICA_UPDATE_CHANNEL=experimental`)
- `feed-releases` - `releases.json`, a signed schema-1 catalog listing every posted non-draft Indica release with its channel, build ID, published date, notes, official release payload URL, exact size and SHA-256. The Ed25519 signature covers the whole canonical catalog, including schema, generation date, order and every field of every entry.

This integrated candidate is designated **0.2.0-exp.4**. Its launcher and optimized runtime must be built with `INDICA_UPDATE_CHANNEL=experimental` and the same `VODKA_BUILD_ID`; a prerelease must never be published to `feed-stable`.

Each branch contains a `latest.json` manifest with the channel, version, build ID, release notes, payload URL, payload size, payload SHA-256, and a signature. The raw feed URL is:

```text
https://raw.githubusercontent.com/PoeticInsanity/Indica/feed-<channel>/latest.json
```

How the launcher handles updates:

1. Stable/default mode uses **Notify**: it checks the signed feed quietly after startup, shows a non-blocking update banner and rail indicator when a newer version exists, and lets the user choose Later or Update. It never auto-installs.
2. Every feed must verify against the Ed25519 public key embedded in the launcher (`df891c2727a8a82d8253a4b4d0a961e536be6f2068b2d571a164a3cce1078edd`) and match the launcher's build channel. The private signing key lives only outside the repository.
3. The payload must come from an official `https://github.com/PoeticInsanity/Indica/releases/download/...` URL for that release tag (or a local `http://127.0.0.1:` test server via `INDICA_UPDATE_FEED_URL` / `INDICA_RELEASES_URL`, and only for local tests). The launcher downloads it, checks the exact size and SHA-256, and stages `feed.json`, `payload.zip`, and the apply helper under `.indica-updates/`.
4. **All releases** (About/Updates and the Version view) fetches and verifies the signed catalog. Opening it only reads the catalog: it never downloads or installs. Each row shows version, channel badge, short build ID, published date, size and an installed marker; the installed row is disabled. Confirming a target validates that exact entry again, names current to target and channel nature, warns for prereleases, cross-channel changes and downgrades (including that v0.1.2 has no release chooser), then downloads and stages the selected entry and hands its payload and signature to the helper. Arbitrary version strings or URLs are never accepted.
5. The default-channel Notify banner keeps its existing channel-scoped behavior; the chooser is an explicit user action and always lists all channels from the verified catalog.
6. After the launcher exits, `indica-update-helper.ps1` backs up every file it replaces or retires under `backups/updates/<timestamp>-<version>/files/`, copies only managed payload files, writes `.indica-managed-files.json`, removes previously managed files omitted by the target payload using that inventory, and rolls back replaced/retired/added files if anything fails. A relaunch is attempted after both success and rollback. Older releases without an inventory only retire the three fixed root files; shader files are never guessed from a folder scan.
7. The helper refuses payload paths under `data/`, `cache/`, `logs/`, `backups/`, `.indica-updates/`, or paths for `launcher-config.json`, `indica-portable.txt`, `.indica-install.lock`, `.indica-managed-files.json`, `mods/ViceHook.ini`, Kerosene user files (`settings.ini`, `state.ini`, `restore_point.ini`, `themes/indica.ini`, `themes/indica-logo.png`), and `vi_radio.toml`. User files are never overwritten or removed by an update.

The legacy per-channel feed carries only the latest available version per channel. The signed catalog is independent of GitHub API ordering and lists every posted release with a verified signed payload. For manual recovery, keep a backup of your previous install folder.

Local-only feed tooling:

- `tools/indica-feed-signer/` - small Rust tool that derives the public key from a hex private key file, signs and verifies unsigned `latest.json` feeds and schema-1 `releases.json` catalogs, and never ships in releases.
- `tools/indica-update/build-payload.py` - assembles a clean deterministic payload zip from the built runtime, launcher, and shader pack (only managed release files).
- `tools/indica-update/build-feed.py` - computes payload SHA-256/size, checks that the signing key matches the launcher's embedded public key and that the payload URL points at the matching Indica release tag, and writes the signed `latest.json`. `--local-test` allows a `http://127.0.0.1:` payload for disposable local tests only.
- `tools/indica-update/build-catalog.py` - builds and signs `releases.json` from release manifests (one `--manifest` per posted release), checks the signer's public key against the launcher's embedded key, and compares production catalogs against the public GitHub Releases list so posted releases or payload assets cannot be omitted and draft/unposted/unknown URLs cannot appear (`--verify-github` is accepted for clarity and production catalogs always check). `--local-test` is for disposable local fixtures only.

## Packages

The lightweight package follows VODKA rc.4's distribution model: the installer, portable ZIP and managed update payload ship the launcher, runtime, approved 211-file shader pack, required support files, branding and licenses. Downloadable graphics runtimes (Direct3D 12 Agility SDK, DLSS family, FSR, XeSS, Streamline, MFG-Unlocker and SDL3) are excluded because the launcher's GPU detection and SHA-256-verified runtime downloader already install and repair them. Existing installs keep their downloaded runtimes, mods, settings, saves and caches across updates.

`scripts/build-indica-light-package.ps1` assembles a clean lightweight payload from the built executables and approved shader pack, optionally writes the portable ZIP and builds `Indica-Setup.exe` through `scripts/build-indica-installer.ps1` (NSIS, per-user, solid LZMA). Pass `-OfflineRuntimeRoot` to include the downloader-managed runtimes for an optional full offline package, or `-IncludeMods -ModsDir` to bundle optional add-ons. `tools/indica-update/build-payload.py` builds the small managed `indica-payload.zip` used by the signed update feeds.

## Build and tests

The runtime uses the Rust toolchain pinned in `rust-toolchain.toml` (1.98.1). The 0.2.0-exp.4 build gates fail an optimized release build when the version metadata is not `0.2.0-exp.4`, `INDICA_UPDATE_CHANNEL` is omitted or not `experimental`, or the shared `VODKA_BUILD_ID` is not a `<commit12>-<yyyyMMddHHmmss>` value. From the repository root:

```powershell
$env:INDICA_UPDATE_CHANNEL = "experimental"
$env:VODKA_BUILD_ID = "<commit12>-<yyyyMMddHHmmss>"
cargo build --release --locked -p larp --bin vodka
```

The launcher frontend uses Node and pnpm, then the Tauri launcher is built with Cargo:

```powershell
cd launcher
pnpm install --frozen-lockfile
pnpm test
pnpm run build
cd src-tauri
$env:INDICA_UPDATE_CHANNEL = "experimental"
$env:VODKA_BUILD_ID = "<commit12>-<yyyyMMddHHmmss>"
cargo build --release --locked
```

The launcher build script requires `0.2.0-exp.4` and `INDICA_UPDATE_CHANNEL=experimental` at compile time and rejects an omitted or wrong channel; release builds also require the shared build ID. The runtime build script applies the same release gate. All displayed and package versions for this candidate agree on `0.2.0-exp.4`: frontend `package.json`, Tauri configuration, launcher Cargo package/lockfile, README status and the runtime `INDICA_VERSION`. The runtime binary is shipped as `indica.exe`, the launcher as `Indica Launcher.exe`, and `indica-version.txt` carries the displayed version. `launcher-config.json` plus an empty `indica-portable.txt` keep launcher state, data, cache, and logs inside a portable install folder.

The public repository's `main` branch is the source of truth. Release payloads are assembled only from clean builds and contain no saves, settings, caches, logs, mod user data, trainer state, or secrets.

## Credits and licenses

### AI-assisted development

I’m **PoeticInsanity**, the maintainer of Indica. I set the project’s direction, test builds in-game and decide what ships. I use AI models through **OpenCode** to help write and review code, investigate bugs and document the project.

- **DeepSeek** helped implement Raw Reflections, port Indica to VODKA rc.4 and fix Ray Reconstruction preset selection.
- **OpenAI GPT-6.3 Astra** helped implement and review rendering changes, analyze performance logs and write documentation.
- **Qwen** helped plan development, review technical findings and coordinate testing.

### Project and upstream credits

Indica is a patched redistribution of **VODKA**, which is itself a standalone Windows fork of `larp`. The original upstream README, including the full upstream license and credits list, is preserved at [docs/UPSTREAM-VODKA-README.md](docs/UPSTREAM-VODKA-README.md).

- **VODKA** by **skuza** and contributors - <https://github.com/skuza-oss/vodka>, baseline tag `v0.9.0-rc.4` - **GPL-3.0-or-later**. Indica's runtime, build system, launcher, and shader pack are derived from VODKA. Upstream contributors credited there include (non-exhaustively) `larpcity/larp` contributors, **recompdev/Tequila** (shader scheduling/pipeline retention ideas and Tequila shader stems), **OceanDrive** by SpaYco and contributors, **joshdude/PengVIn**, **larp-more-better**, **GIMZZY**, **DropItLikeItsHot**, **MiniXS**, **Boxon**, and the many VODKA PR authors listed in the preserved upstream README.
- **[larp-more-better (LMB) v0.8.0](https://github.com/larp-more-better/larp-more-better/tree/v0.8.0)** and **[Beer](https://github.com/readmet3xt-lab/Beer-by-Foxhound)** - Indica adapts LMB's [title hooks](https://github.com/larp-more-better/larp-more-better/blob/v0.8.0/crates/larp-hle/src/rrtitle.rs) and [Raw Reflections pipeline](https://github.com/larp-more-better/larp-more-better/blob/v0.8.0/crates/larp-gpu/src/rrraw.rs) under **GPL-3.0-or-later**. [LMB's credits](https://github.com/larp-more-better/larp-more-better/blob/v0.8.0/CREDITS.md) identify Beer as the source of raw reflection Ray Reconstruction.
- **Indica**, maintained by **PoeticInsanity** with the AI assistance credited above - Purple Haze launcher branding/theme/leaf art, Indica-specific defaults and localization updates, Classic/Modern/Custom keyboard schemes, Steam shortcut integration, optional experiment toggles and diagnostics, signed update feed and rollback helper, Kerosene theme integration, and rebase work. Indica-authored changes are provided under **GPL-3.0-or-later**.
- **Kerosene** by **ACDevkit** and contributors - <https://github.com/ACDevkit/Kerosene> (also `https://kerosene.gg`) - **MIT**. Kerosene is installed as a separate mod package (`mods/Kerosene.asi` and `mods/Kerosene/`), not part of this source repository. Its bundled `licenses/` folder contains the Kerosene license, ViceHook notice, and third-party notices.
- **ViceHook** - <https://github.com/0x000NULL/vicehook> and <https://github.com/ACDevkit/vicehook>. ViceHook is the mod/plugin host bundled with the Kerosene package; its notice is included in Kerosene's `licenses/ViceHook-NOTICE.md`.
- **GTA-VI-Spotify-Radio** by **c4k3ss** - <https://github.com/c4k3ss/GTA-VI-Spotify-Radio>, v0.3.3 - **MIT**. Optional `vi_radio.asi` plugin parked off by default; not part of this source repository.
- Third-party source retained in `third-party/` keeps its own licenses (for example libdeflate under MIT and Opus under BSD); see the license files in those directories and in the upstream README.
- Microsoft, NVIDIA, AMD, and other SDK/runtime components installed at runtime (such as D3D12 Agility SDK, DLSS, FidelityFX, XeSS, Streamline, SDL3) remain subject to their own licenses and are not redistributed as game assets in this repository.

This project is independent of and not endorsed by the game's developer, publisher, or any console platform holder. No original game files or proprietary SDK binaries are included here.
