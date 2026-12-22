# Indica

Private-use Indica build: a patched, VODKA-based compatibility layer and Purple Haze launcher for a game copy you supply, maintained by **PoeticInsanity**. Indica is an unlisted personal project for its owner and authorized friends; it is not an official upstream release and is not affiliated with the game's developer or publisher.

This repository and its release payloads contain **no original game files, game code, assets, saves, caches, logs, trainer state, SDK binaries, or secrets**. Use it only with your own legally obtained copy of the Xbox Series title.

- Upstream base: **VODKA v0.9.0-rc.4** by **skuza** - <https://github.com/skuza-oss/vodka/releases/tag/v0.9.0-rc.4>
- Indica repository: <https://github.com/PoeticInsanity/Indica> (public but unlisted; releases are delivered through the signed feed described below)
- License: **GPL-3.0-or-later** (see [LICENSE](LICENSE)); upstream and third-party notices are listed under [Credits and licenses](#credits-and-licenses)

## Status: 0.2.0-exp.3 experimental

**0.2.0-exp.3** is the current experimental prerelease candidate, built on **VODKA v0.9.0-rc.4** with the Indica 0.2.0 controls/launcher integration and the experimental Raw Reflections backend. Experimental updates use the signed `feed-experimental` channel and require the launcher to be built with `INDICA_UPDATE_CHANNEL=experimental`. Stable **0.1.2** remains the published `feed-stable` release and its install/rollback copy.

This integrated candidate preserves the upstream rc.4 runtime (frame pacing, Reflex, memory, submission, snapshots, driver guard, and shader-cache improvements) and carries the active experimental Raw Reflections backend. `Stock` stays the default; `Raw Reflections` maps to `LARP_RR_RAW=1` with Hooks title mode (`LARP_RR_RAW_TITLE=hooks`) so Indica can stand back down to Stock per frame. `Light` and Raw Sun Shadow Reconstruction remain saved preferences only: they are inactive in this build and never activate deferred GPU features or change Stock cache identity.

0.2.0-exp.3 carries:

- The full upstream VODKA v0.9.0-rc.4 runtime, including its frame pacing, ray-reconstruction, shader-pack guard, and CPU scheduling changes.
- The experimental Raw Reflections backend for the five Raw RR programs, with separate shader-cache entries for Raw/stock variants, opt-in diagnostics that are off by default, and safe Stock fallback.
- Indica's Purple Haze launcher theme, leaf brand art, localized controls, custom About/Version views, Classic keybinding defaults, and F4-only Kerosene/console setup (`console_key=none`, `reload_key=none` in `ViceHook.ini`).
- Classic, Modern, and Custom keyboard/mouse schemes. **Classic** is the default and follows the GTA V keyboard layout, including separate keyboard flight controls.
- Steam integration: add or remove an Indica entry in Steam with bundled GTA VI grid art, create or remove the quick-play desktop shortcut, and optionally close a running Steam client before Play.
- An NVIDIA shader-heap profile setting the driver to **2048 MiB** (`0x80000000`), with a one-click Apply in **System -> Health**.
- The Indica RR per-mode preset rule: auto **E** for DLAA / Ultra Quality / Quality / Balanced and auto **F** for Performance / Ultra Performance. The launcher strips `LARP_RR_PRESET` so this rule applies.
- `LARP_SECONDARY_MIP_BIAS=1` forced by the launcher on Play to keep the Indica look.
- RR hit-distance snapshot and camera view guides for GI High, with the launcher's opt-in slow-submit stage timing.
- Optional Indica experiment toggles, all off or stock by default (see below).
- Spotify Radio plugin support through the optional `spotifyMod` toggle.
- Kerosene 0.14.1-alpha with the matching ViceHook package, pinned to **F4** only and shipped with the clean Indica Purple Haze theme. No personal trainer settings, state, or restore point are bundled in the release package.
- A signed private update feed, Notify update UI, and rollback-safe apply helper for the launcher.

## Launcher toggles

The launcher forwards these opt-in settings to the runtime. Defaults stay at stock upstream behavior unless noted. All diagnostic toggles are off by default and add no logging while off.

| Launcher setting | Runtime effect | Default |
| --- | --- | --- |
| Diagnostics (`diagEnabled`) | Sets `LARP_INDICA_DIAG=1` and writes a frame CSV to `logs/indica-frames-<timestamp>.csv` plus an on-exit summary | Off |
| Slow submit timing (`slowSubmit`) | Sets `LARP_SLOW_SUBMIT_MS=10` for Play so submissions taking 10 ms or more log a per-stage breakdown | Off |
| 16x anisotropic filtering (`aniso16`) | Sets `LARP_ANISO_16=1` (optional visual change; needs a pipeline prepare) | Off |
| Ray Reconstruction denoiser (`rrDenoiser`) | `Stock` keeps Indica native filtering. `Raw Reflections` activates the experimental raw reflection backend with Hooks title mode (`LARP_RR_RAW=1`, `LARP_RR_RAW_TITLE=hooks`) and requires Ray Reconstruction and a restart. `Light` is reserved and inactive in this build. | Stock |
| Raw Sun Shadow Reconstruction (`sunRr`) | Reserved for the deferred Raw Sun Shadow Reconstruction work and inactive in this build. A saved preference is preserved without activating GPU features or changing pipeline identity. | Off |
| CPU placement (`cpuPlacement`) | `X3D CCD` sets `LARP_THIN_CORES=fast` to keep deferred-list translators on the fast CCD of dual-CCD X3D CPUs | Auto (unset) |
| List translator priority (`listPriority`) | `On` sets `LARP_TITLE_PRIORITY_MAX=1`; `Legacy` sets it to `off` | Auto (unset) |
| Translator threads (`translatorThreads`) | `4`, `6`, or `8` sets `LARP_THIN_THREADS` | Auto (unset) |
| Spotify Radio (`spotifyMod`) | Renames the parked `mods/vi_radio.asi.off` plugin to `mods/vi_radio.asi` for Play and parks it again when off | Off |

Notes:

- `rrDenoiser=raw` activates the experimental Raw chain (`LARP_RR_RAW=1` + `LARP_RR_RAW_TITLE=hooks`); these switches key shader/pipeline identity, and Raw translations use separate cache entries from Stock and quad/base variants.
- `rrDenoiser=light` and `sunRr` only forward inactive switches (`LARP_RR_DENOISER=light`, `LARP_SUN_RR`) so older profiles load without errors. The runtime treats `light` as Stock, contains no Raw Sun integration, and keeps both switches runtime-only in the pipeline manifest: saved preferences are preserved without activating deferred GPU features or invalidating Stock caches. `LARP_PANEL_KEY` and the other runtime-only launcher switches remain cache-neutral.
- `listPriority=on` (title thread priority cap) and `cpuPlacement=x3d` remain candidate toggles; enable them only for local A/B testing.
- The NVIDIA shader-heap fix is applied from **System -> Health**. It is a set-and-forget per-user driver profile for the game executable and can be re-applied from the same screen.
- The optional Spotify Radio plugin is `c4k3ss/GTA-VI-Spotify-Radio` v0.3.3 (`vi_radio.asi`, MIT). It is not included in the base payload; when you add it, keep it parked as `mods/vi_radio.asi.off` so the launcher owns it. Its `vi_radio.toml` should keep `auto_update = false`, `auto_update_rc = false`, and `controller_skip = false` so no extra controller binding is introduced.
- When Diagnostics is enabled, `logs/launcher.log` also records an `Indica session:` header line with the active launcher version, update channel, profile, data folder, display/RT/DLSS values, and toggle states for that Play session.
- `LARP_RR_PRESET` is stripped by the Indica launcher so the RR auto E/F preset applies.

## Updates

Indica uses its own **Ed25519-signed** update feed instead of VODKA's upstream updater. The public/unlisted repository hosts two feed branches:

- `feed-stable` - stable builds such as `0.1.2` (launcher built with `INDICA_UPDATE_CHANNEL=stable`, the default)
- `feed-experimental` - prerelease builds such as `0.2.0-exp.3` (launcher built with `INDICA_UPDATE_CHANNEL=experimental`)

This integrated candidate is designated **0.2.0-exp.3**. Its launcher must be built with `INDICA_UPDATE_CHANNEL=experimental` so it reads `feed-experimental`; a prerelease must never be published to `feed-stable`.

Each branch contains a `latest.json` manifest with the channel, version, build ID, release notes, payload URL, payload size, payload SHA-256, and a signature. The raw feed URL is:

```text
https://raw.githubusercontent.com/PoeticInsanity/Indica/feed-<channel>/latest.json
```

How the launcher handles updates:

1. Stable/default mode uses **Notify**: it checks the signed feed quietly after startup, shows a non-blocking update banner and rail indicator when a newer version exists, and lets the user choose Later or Update. It never auto-installs.
2. Every feed must verify against the Ed25519 public key embedded in the launcher (`df891c2727a8a82d8253a4b4d0a961e536be6f2068b2d571a164a3cce1078edd`) and match the launcher's build channel. The private signing key lives only outside the repository.
3. The payload must come from an official `https://github.com/PoeticInsanity/Indica/releases/download/...` URL (or a local `http://127.0.0.1:` test server via `INDICA_UPDATE_FEED_URL`). The launcher downloads it, checks the exact size and SHA-256, and stages `feed.json`, `payload.zip`, and the apply helper under `.indica-updates/`.
4. After the launcher exits, `indica-update-helper.ps1` backs up every file it replaces under `backups/updates/<timestamp>-<version>/files/`, copies only managed payload files, and rolls back replaced/added files if anything fails. A relaunch is attempted after both success and rollback.
5. The helper refuses payload paths under `data/`, `cache/`, `logs/`, `backups/`, `.indica-updates/`, or paths for `launcher-config.json`, `indica-portable.txt`, `.indica-install.lock`, `mods/ViceHook.ini`, Kerosene user files (`settings.ini`, `state.ini`, `restore_point.ini`, `themes/indica.ini`, `themes/indica-logo.png`), and `vi_radio.toml`. User files are never overwritten by an update.

The feed carries only the latest available version per channel. "Other versions" rollback is not offered by the feed; keep a backup of the previous install folder (for example the old `0.1.1` stable install) to roll back manually.

Local-only feed tooling:

- `tools/indica-feed-signer/` - small Rust tool that derives the public key from a hex private key file, signs unsigned feed JSON, and verifies signed feeds.
- `tools/indica-update/build-payload.py` - assembles a clean deterministic payload zip from the built runtime, launcher, and shader pack (only managed release files).
- `tools/indica-update/build-feed.py` - computes payload SHA-256/size, checks that the signing key matches the launcher's embedded public key and that the payload URL points at the matching Indica release tag, and writes the signed `latest.json`.

## Build and tests

The runtime uses the Rust toolchain pinned in `rust-toolchain.toml` (1.98.1). From the repository root:

```powershell
cargo build --release --locked -p larp --bin vodka
```

The launcher frontend uses Node and pnpm, then the Tauri launcher is built with Cargo. The frontend baseline is 415 tests plus any new integration tests:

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

Release launchers pass `INDICA_UPDATE_CHANNEL=stable` (or `experimental` for this prerelease) at compile time; the default in code stays `stable`. Set `VODKA_BUILD_ID` to a shared `<commit12>-<yyyyMMddHHmmss>` value for both the runtime and launcher release builds so their core-mismatch check pairs them. All displayed and package versions for this candidate agree on `0.2.0-exp.3`: frontend `package.json`, Tauri configuration, launcher Cargo package/lockfile, and the runtime `INDICA_VERSION`. The runtime binary is shipped as `indica.exe`, the launcher as `Indica Launcher.exe`, and `indica-version.txt` carries the displayed version. `launcher-config.json` plus an empty `indica-portable.txt` keep launcher state, data, cache, and logs inside a portable install folder.

The public repository's `main` branch is the source of truth. Release payloads are assembled only from clean builds and contain no saves, settings, caches, logs, mod user data, trainer state, or secrets.

## Credits and licenses

Indica is a patched redistribution of **VODKA**, which is itself a standalone Windows fork of `larp`. The original upstream README, including the full upstream license and credits list, is preserved at [docs/UPSTREAM-VODKA-README.md](docs/UPSTREAM-VODKA-README.md).

- **VODKA** by **skuza** and contributors - <https://github.com/skuza-oss/vodka>, baseline tag `v0.9.0-rc.4` - **GPL-3.0-or-later**. Indica's runtime, build system, launcher, and shader pack are derived from VODKA. Upstream contributors credited there include (non-exhaustively) `larpcity/larp` contributors, **recompdev/Tequila** (shader scheduling/pipeline retention ideas and Tequila shader stems), **OceanDrive** by SpaYco and contributors, **joshdude/PengVIn**, **larp-more-better**, **GIMZZY**, **DropItLikeItsHot**, **MiniXS**, **Boxon**, and the many VODKA PR authors listed in the preserved upstream README.
- **LMB** and **Beer** - RR and raw-reflection experiment references behind the Indica RR selector options and the 0.2.0 Raw RR research. Raw Reflections is active experimental in `0.2.0-exp.3`; the Light denoiser and Raw Sun integration remain deferred/inactive.
- **Indica changes** by **PoeticInsanity** - Purple Haze launcher branding/theme/leaf art, Indica-specific defaults and localization updates, Classic/Modern/Custom keyboard schemes, Steam shortcut integration, optional experiment toggles and diagnostics, signed update feed and rollback helper, Kerosene theme integration, and rebase work. Indica-authored changes are provided under **GPL-3.0-or-later**.
- **Kerosene** by **ACDevkit** and contributors - <https://github.com/ACDevkit/Kerosene> (also `https://kerosene.gg`) - **MIT**. Kerosene is installed as a separate mod package (`mods/Kerosene.asi` and `mods/Kerosene/`), not part of this source repository. Its bundled `licenses/` folder contains the Kerosene license, ViceHook notice, and third-party notices.
- **ViceHook** - <https://github.com/0x000NULL/vicehook> and <https://github.com/ACDevkit/vicehook>. ViceHook is the mod/plugin host bundled with the Kerosene package; its notice is included in Kerosene's `licenses/ViceHook-NOTICE.md`.
- **GTA-VI-Spotify-Radio** by **c4k3ss** - <https://github.com/c4k3ss/GTA-VI-Spotify-Radio>, v0.3.3 - **MIT**. Optional `vi_radio.asi` plugin parked off by default; not part of this source repository.
- Third-party source retained in `third-party/` keeps its own licenses (for example libdeflate under MIT and Opus under BSD); see the license files in those directories and in the upstream README.
- Microsoft, NVIDIA, AMD, and other SDK/runtime components installed at runtime (such as D3D12 Agility SDK, DLSS, FidelityFX, XeSS, Streamline, SDL3) remain subject to their own licenses and are not redistributed as game assets in this repository.

This project is independent of and not endorsed by the game's developer, publisher, or any console platform holder. No original game files or proprietary SDK binaries are included here.
