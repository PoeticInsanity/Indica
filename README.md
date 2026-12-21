# Indica

Private-use Indica build: a patched, VODKA-based compatibility layer and Purple Haze launcher for a game copy you supply, maintained by **PoeticInsanity**. Indica is an unlisted personal project for its owner and authorized friends; it is not an official upstream release and is not affiliated with the game's developer or publisher.

This repository and its release payloads contain **no original game files, game code, assets, saves, caches, logs, trainer state, SDK binaries, or secrets**. Use it only with your own legally obtained copy of the Xbox Series title.

- Upstream base: **VODKA v0.9.0-rc.2** by **skuza** - <https://github.com/skuza-oss/vodka/releases/tag/v0.9.0-rc.2>
- Indica repository: <https://github.com/PoeticInsanity/Indica> (public but unlisted; releases are delivered through the private signed feed described below)
- License: **GPL-3.0-or-later** (see [LICENSE](LICENSE)); upstream and third-party notices are listed under [Credits and licenses](#credits-and-licenses)

## Status: 0.2.0 experimental

The active line is **0.2.0**, rebased from the previous VODKA v0.8.1 base onto VODKA **v0.9.0-rc.2**. The experimental build is versioned **0.2.0-exp.2**; stable **0.2.0** is published only after the owner's heavy-action A/B runs and a 45-60 minute stability soak pass. The previous stable **0.1.1** install remains the rollback copy until then.

v0.9.0-rc.2 adds upstream Rain Fix default-on (with a one-time launcher migration and preserved opt-out), shader-pack mismatch guards, the Blackwell wide-tile shadow digest update, TAA jitter guard under external upscalers, virtual/long path normalization, safe texture release, and heap rollback fixes. Indica keeps its own launcher branding, signed update feed, optional experimental toggles, and per-mode RR E/F preset rule.

0.2.0-exp.2 carries:

- The full upstream v0.9.0-rc.2 runtime, including its frame pacing, ray-reconstruction, secondary mip bias, and CPU scheduling changes.
- Indica's Purple Haze launcher theme, leaf brand art, localized controls, custom About/Version views, and F4-only Kerosene/console setup (`console_key=none`, `reload_key=none` in `ViceHook.ini`; no new conflicting keyboard or gamepad bindings).
- Indica's visual and gameplay defaults, including LMB-matched Quality preset values, experimental RT on by default, and `LARP_SECONDARY_MIP_BIAS=1` forced by the launcher to keep the v0.8.1 look.
- The preserved configuration for the owner's machine: 2560x1440, DLSS Quality, RR auto E/F, DLSS preset K, frame generation 2x, 30 fps cap, and draw/crowd/traffic density at 150%. The launcher does not silently enable extra performance changes.
- Optional experiment toggles, all off or stock by default (see below).
- Kerosene **0.14.1-alpha** with the matching ViceHook package, merged while preserving the Indica theme, logo, Kerosene settings, state, and restore point. This merge is verified on the experimental install first.
- A signed private update feed and rollback-safe apply helper for the launcher.

## Launcher toggles

The launcher forwards these opt-in settings to the runtime. Defaults stay at stock upstream behavior unless noted; local A/B testing decides whether any candidate becomes a default.

| Launcher setting | Runtime effect | Default |
| --- | --- | --- |
| Diagnostics (`diagEnabled`) | Sets `LARP_INDICA_DIAG=1` and writes a frame CSV to `logs/indica-frames-<timestamp>.csv` | Off |
| Slow submit timing (`slowSubmit`) | Sets `LARP_SLOW_SUBMIT_MS=10` for Play so submissions taking 10 ms or more log a per-stage breakdown | Off |
| 16x anisotropic filtering (`aniso16`) | Sets `LARP_ANISO_16=1` (optional visual change) | Off |
| CPU placement (`cpuPlacement=x3d`) | Sets `LARP_THIN_CORES=fast` to keep translator work on the fast CCD of dual-CCD X3D CPUs | Auto (unset) |
| Title list priority (`listPriority`) | `on` sets `LARP_TITLE_PRIORITY_MAX=1`; `legacy` sets it to `off` | Auto (unset) |
| Translator threads (`translatorThreads`) | `4`, `6`, or `8` sets `LARP_THIN_THREADS` | Auto (unset) |
| Spotify Radio (`spotifyMod`) | Renames the parked `mods/vi_radio.asi.off` plugin to `vi_radio.asi` for Play | Off |

Notes:

- `listPriority=on` (title thread priority cap) and `cpuPlacement=x3d` remain candidate toggles only; they are not claimed as verified wins until local A/B runs show a benefit.
- The Spotify Radio plugin is `c4k3ss/GTA-VI-Spotify-Radio` v0.3.3 (`vi_radio.asi`, MIT). It is parked as `mods/vi_radio.asi.off` with `mods/vi_radio.toml` keeping `auto_update = false`, `auto_update_rc = false`, and `controller_skip = false`, so the launcher owns the plugin and no extra controller binding is introduced.
- When Diagnostics is enabled, `logs/launcher.log` also records an `Indica session:` header line with the active launcher version, update channel, profile, data folder, display/RT/DLSS values, and toggle states for that Play session.
- `LARP_RR_PRESET` is stripped by the Indica launcher so the RR auto E/F preset applies.

### Local session report

`tools/indica-test-report.py` is a local-only helper (never shipped in a release payload). It reads `logs/launcher.log`, optional frame CSV from the Diagnostics toggle, hitch lines, and the `INDICA_DIAG summary` line, then prints a compact session summary or compares a candidate session against a saved baseline:

```powershell
python tools/indica-test-report.py --log logs\launcher.log
python tools/indica-test-report.py --log baseline.log --json-out baseline.json
python tools/indica-test-report.py --log candidate.log --baseline baseline.json
```

The report requires `--log`, derives each present window's FPS from `frames * 1,000,000 / total_interval_us`, separates startup windows (draws < 1500), the first high-draw world-entry window and the remaining steady gameplay windows, and marks startup-only logs as insufficient data. It checks the 30 fps floor on steady gameplay windows, reports runtime hitch warnings separately, and uses the per-frame CSV (draws >= 1500 rows only) for exact 50/65/100 ms interval counts and tail percentiles. Use the same route/action and warm-up for baseline and candidate runs.

## Updates

Indica uses its own **Ed25519-signed** update feed instead of VODKA's upstream updater. The public/unlisted repository hosts two feed branches:

- `feed-experimental` - prerelease builds such as `0.2.0-exp.2` (launcher built with `INDICA_UPDATE_CHANNEL=experimental`)
- `feed-stable` - stable builds such as `0.2.0` (launcher built with `INDICA_UPDATE_CHANNEL=stable`, the default)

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

The feed carries only the latest available version per channel. "Other versions" rollback is not offered by the feed; keep a backup of the previous install folder (for example the stable 0.1.1 install) to roll back manually.

Local-only feed tooling:

- `tools/indica-feed-signer/` - small Rust tool that derives the public key from a hex private key file, signs unsigned feed JSON, and verifies signed feeds.
- `tools/indica-update/build-payload.py` - assembles a clean deterministic payload zip from the built runtime, launcher, and shader pack (only managed release files).
- `tools/indica-update/build-feed.py` - computes payload SHA-256/size, checks that the signing key matches the launcher's embedded public key and that the payload URL points at the matching Indica release tag, and writes the signed `latest.json`.

## Build and tests

The runtime uses the Rust toolchain pinned in `rust-toolchain.toml` (1.98.1). From the repository root:

```powershell
cargo build --release --locked -p larp --bin vodka
```

The launcher frontend uses Node and pnpm, then the Tauri launcher is built with Cargo:

```powershell
cd launcher
pnpm install
pnpm test
pnpm build
cd src-tauri
cargo build --release --locked
```

Release launchers pass `INDICA_UPDATE_CHANNEL=experimental` or `stable`. The runtime binary is shipped as `indica.exe`, the launcher as `Indica Launcher.exe`, and `indica-version.txt` carries the displayed version. `launcher-config.json` plus an empty `indica-portable.txt` keep launcher state, data, cache, and logs inside a portable install folder.

The public repository's `main` branch is the source of truth. Release payloads are assembled only from clean builds and contain no saves, settings, caches, logs, mod user data, trainer state, or secrets.

## Credits and licenses

Indica is a patched redistribution of **VODKA**, which is itself a standalone Windows fork of `larp`. The original upstream README, including the full upstream license and credits list, is preserved at [docs/UPSTREAM-VODKA-README.md](docs/UPSTREAM-VODKA-README.md).

- **VODKA** by **skuza** and contributors - <https://github.com/skuza-oss/vodka>, baseline tag `v0.9.0-rc.2` - **GPL-3.0-or-later**. Indica's runtime, build system, launcher, and shader pack are derived from VODKA. Upstream contributors credited there include (non-exhaustively) `larpcity/larp` contributors, **recompdev/Tequila** (shader scheduling/pipeline retention ideas and Tequila shader stems), **OceanDrive** by SpaYco and contributors, **joshdude/PengVIn**, **larp-more-better**, **GIMZZY**, **DropItLikeItsHot**, **MiniXS**, **Boxon**, and the many VODKA PR authors listed in the preserved upstream README.
- **Indica changes** by **PoeticInsanity** - Purple Haze launcher branding/theme/leaf art, Indica-specific presets and localization updates, optional experiment toggles and diagnostics, signed update feed and rollback helper, Kerosene integration, and rebase work. Indica-authored changes are provided under **GPL-3.0-or-later**.
- **Kerosene** by **ACDevkit** and contributors - <https://github.com/ACDevkit/Kerosene> (also `https://kerosene.gg`) - **MIT**. Kerosene is installed as a separate mod package (`mods/Kerosene.asi` and `mods/Kerosene/`), not part of this source repository. Its bundled `licenses/` folder contains the Kerosene license, ViceHook notice, and third-party notices.
- **ViceHook** - <https://github.com/0x000NULL/vicehook> and <https://github.com/ACDevkit/vicehook>. ViceHook is the mod/plugin host bundled with the Kerosene package; its notice is included in Kerosene's `licenses/ViceHook-NOTICE.md`.
- **GTA-VI-Spotify-Radio** by **c4k3ss** - <https://github.com/c4k3ss/GTA-VI-Spotify-Radio>, v0.3.3 - **MIT**. Optional `vi_radio.asi` plugin parked off by default; not part of this source repository.
- Third-party source retained in `third-party/` keeps its own licenses (for example libdeflate under MIT and Opus under BSD); see the license files in those directories and in the upstream README.
- Microsoft, NVIDIA, AMD, and other SDK/runtime components installed at runtime (such as D3D12 Agility SDK, DLSS, FidelityFX, XeSS, Streamline, SDL3) remain subject to their own licenses and are not redistributed as game assets in this repository.

This project is independent of and not endorsed by the game's developer, publisher, or any console platform holder. No original game files or proprietary SDK binaries are included here.
