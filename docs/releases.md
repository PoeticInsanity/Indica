# Releases and updates

How an Indica release is numbered, built and published, and what the launcher verifies before it installs an
update. Current public stable is Indica 0.3.3 (26 December 2026, Coroq 1.5.1); Indica 0.3.2 remains available and is
superseded by 0.3.3, Indica 0.3.1 remains available and is superseded, and Indica 0.3.0 (Coroq 1.5.0 base) remains the
previous stable release. Indica 0.3.3 is published on GitHub Releases, mirrored on GTAHub and offered through the signed
stable update feed in the launcher under **Settings > Updates**. Indica Classic 0.4.0 RC1 (package `0.4.0-rc.1`,
display `0.4.0 RC.1`) is a **public prerelease** on the Coroq 1.6.1 base using the frozen optimized engine and watch
from the internal 0.4.0 Alpha 1 preview. It is published as a GitHub prerelease and mirrored on GTAHub; no update feed
carries it and Indica 0.3.3 remains the stable default.

Release downloads and notes are published on [GitHub Releases](https://github.com/PoeticInsanity/Indica/releases) and mirrored on [GTAHub](https://git.gtahub.st/PoeticInsanity/Indica/releases). The updater itself always verifies signed feed metadata described below.

**On this page:** [Versions and channels](#versions-and-channels) · [Indica 0.4.0 RC.1](#indica-040-rc1) · [Indica 0.3.3](#indica-033) · [Stable release and PGO](#stable-release-and-pgo) · [Making a release](#making-a-release) · [Complete-tree payload and parity (no stripped fork)](#complete-tree-payload-and-parity-no-stripped-fork) · [Bundled QoL payloads (0.3.1 payload set, carried by 0.3.2)](#bundled-qol-payloads-031-payload-set-carried-by-032) · [PGO evaluation (0.3.3)](#pgo-evaluation-033) · [PGO evaluation (0.3.2)](#pgo-evaluation-032) · [PGO evaluation (0.3.1)](#pgo-evaluation-031) · [PGO evaluation (stable)](#pgo-evaluation-stable) · [Update assets and roles](#update-assets-and-roles) · [The signed update feed](#the-signed-update-feed) · [How the launcher updates](#how-the-launcher-updates) · [Stable updater gate (0.3.0)](#stable-updater-gate-030) · [Repair](#repair) · [Published RC1 audit and RC2 migration](#published-rc1-audit-and-rc2-migration)

## Versions and channels

Indica follows [Semantic Versioning](https://semver.org/) on its own 0.x line. Indica Classic 0.4.0 RC1 is a
**public prerelease** on the Coroq 1.6.1 base, with canonical launcher semantic/Cargo version `0.4.0-rc.1`,
display `0.4.0 RC.1`, package/portable folder `Indica-0.4.0-rc.1`; it uses the frozen optimized engine and watch
from the internal 0.4.0 Alpha 1 preview (no new PGO profile or engine rebuild for RC1) and those binaries keep
internal `0.4.0-alpha.1` metadata. It is published as a GitHub prerelease and mirrored on GTAHub; no update feed
carries RC1 and no stability or performance claim is made. Current public stable remains Indica 0.3.3 (26 December
2026) on the Coroq 1.5.1 base, following 0.3.2 (which remains available and is superseded by 0.3.3); 0.3.1 remains
available and is superseded, and Indica 0.3.0 remains the previous stable release on the Coroq 1.5.0 base.

Indica 0.3.3 is a published stable release (GitHub Releases, mirrored on GTAHub, and offered through the signed
stable update feed). Its engine is a **fresh-profile PGO build** whose strict gate passed (profile
`engine/pgo/coroq.profdata`, 17,813,536 bytes, SHA-256
`1ec5af7148154a369948b2273bdd39bc6eb96987ce54aee656f25573dd863f04`; 0 functions without profile data, 0 mismatches,
1280 KiB override, freshness and size guards passed, exit 0). Earlier 0.3.3 frozen T1905 upload-ready candidate
PGO/version metadata and hashes recorded in this page are history/evidence for that frozen candidate only, not the
0.3.3 release; no live gameplay, installer or update-feed validation is claimed.

The 0.3.2 and older versioning records remain historical: 0.3.2 and 0.3.1 used Option A engine workspace/crate
metadata `0.3.1` for PGO profile symbol compatibility while their user-visible display/resource and
launcher/CLI/installer/setup were `0.3.2`/`0.3.1`; 0.3.0 shared numeric version `0.3.0.0` with RC1/RC2. Ordering is
always by semantic version or prerelease (`0.3.3` > `0.3.2` > `0.3.1` > `0.3.0`, and `0.3.0-rc.2` > `0.3.0-rc.1`,
`0.3.0` > `0.3.0-rc.N`), never by numeric assembly version.

The updater has two channels, each on its own signed feed branch:

| Channel | Versions accepted | Feed branch | Default build |
| --- | --- | --- | --- |
| `stable` | `0.Y.Z` with no prerelease | `indica-update-stable` | stable builds |
| `rc` | `-rc.N` prereleases only (N >= 1, e.g. `0.3.3-rc.1`; beta/test/exp are refused) | `indica-update-rc` | prerelease builds |

A prerelease build defaults to `rc`; a stable build defaults to `stable`. An explicit choice in **Settings > Updates** is
preserved. Legacy `beta`/`testers` update-channel settings from the old Coroq launcher normalize to the build default and
never select another product or feed. Channels are strict: a stable feed may not offer a prerelease, an rc feed accepts
only `-rc.N` with N >= 1 (beta/test/exp/rc.0 are refused), and a version from the upstream Coroq 1.x line (including
1.5.0 and 1.5.1) is refused even if signed. Indica 0.3.3 is the current public stable release and is offered on the
stable channel; the RC channel carries no 0.3.3 prerelease.

## Indica 0.4.0 RC.1

**Public prerelease - Indica Classic 0.4.0 RC1 (package `0.4.0-rc.1`, display `0.4.0 RC.1`) - based on Coroq 1.6.1
(commit `169824f2a324403f9921888d823331c2b6419e31`) with the frozen optimized engine and watch from the internal
0.4.0 Alpha 1 preview.** It is published as a GitHub prerelease, mirrored on GTAHub and offered as manual downloads;
no update feed carries it. **Indica 0.3.3 remains the current public stable release** and the signed stable update
feed continues to offer 0.3.3. No stability or performance claim is made. The player-facing
[What's New in Indica Classic 0.4.0 RC1](../launcher/RELEASE_NOTES.md) carries the comparison with 0.3.3, Indica Flow
vs frame generation and where to find it, upstream 1.6.0/1.6.1 graphics and controls, IndicaFX/CandyBody, F10
achievements and sound, retained features, TrueKeys and download-only mods, install/update steps and all disclosures.

- **Version and assets:** canonical launcher semantic/Cargo version `0.4.0-rc.1`, display `0.4.0 RC.1`; public
  assets are `IndicaSetup.exe` (full unsigned installer), `Indica-windows-x64.zip` (portable package with top
  folder `Indica-0.4.0-rc.1`), `Indica-0.4.0-rc.1-source.zip` (matching public commit, excluding `bin`),
  `RELEASE-NOTES.md` and `SHA256SUMS-release.txt`. No `indica-payload.zip` or signed feed is published for RC1;
  the stable 0.3.3 assets and `indica-update-stable` feed remain unchanged.
- **Frozen optimized engine:** `native/coroq-engine.exe` is preserved byte-for-byte at 61,550,592 bytes, SHA-256
  `74249e84e809ce2e06bd271b931583940d5175efd4e39e86c7115096c1384844`, and `native/coroq-watch.exe` at 344,576 bytes,
  SHA-256 `c968d2b0c67703379e523ae1d5da49d6edb5bfdf46728b087b5f0a2e29c06768`. No new PGO capture, profile commit
  or engine rebuild was made for RC1. The frozen engine and watch binaries retain internal `0.4.0-alpha.1` version
  metadata; this is disclosed and intentional. The tree carries the Alpha 1 profile (`engine/pgo/coroq.profdata`,
  21,575,216 bytes, SHA-256 `f7a4226e527d7367131736a3d3fe659334484581d6c344dde8d92212f25717d2`).
- **Base changes from 0.3.3:** complete Coroq 1.6.1 merges upstream 1.6.0 and 1.6.1: Indica Flow (one extra real
  frame between the game's frames, not frame generation; above Frame generation in launcher Graphics and F10),
  HDR look, Color filter, Sharp Ray Reconstruction reflections with Reflection grain filter, Steadier bounced
  light, RCAS for DLSS, XeSS FG x3/x4, Lighter DLSS, MFG Unlocker version choice, 16:10 aspect, 80 FPS cap, Focus
  and DLSS 5 keys, expanded DualSense options, Portable mode, `.asi` mods, first-start Image look, F9 latency and
  the 1.6.1 sky/ground square and Heat haze fixes. Indica Classic keeps its Indica/Modern key layout; the
  upstream PC standard layout is not offered as a third choice and existing PC layout files parse as Custom.
- **Indica features:** IndicaFX (Powered by CandyFX) and CandyBody remain; F10 achievements capture, viewing,
  notices, pages, bridges and translations remain; six curated presets, QoL improvements, saves, backups, mods and
  launcher branding remain. The former movement bridge and its external script loader are removed from compiled
  code, menus, settings rows, visible strings, guides, notices and credits.
- **F10 achievements and unlock timing:** RC builds enable F10 achievements and notices by default; explicit
  environment `COROQ_LAUNCHER_ACHIEVEMENTS=0` and persisted achievement/notice opt-outs are honored. A genuine
  new game (no real save container in the active profile's saves tree) seeds the achievements store and skips the
  60-second quiet catch-up; existing/imported saves keep quiet sync, storage-only and settings-only containers do
  not count, unreadable/unknown save states fail safe to quiet sync, restarts preserve seeded state and duplicate
  reports stay silent.
- **Embedded unlock sound and terms:** the user-supplied 20,826-byte MP3 (SHA-256
  `fc91ac82495869b191e70a3bf555f7f5b44ef63704da0bae4106414bb1f40bae`) is embedded unchanged in
  `coroq-desktop.exe` as resource `indica-achievement-unlock.mp3` and played asynchronously once per confirmed live
  unlock after the durable bridge ack. Achievement/notice opt-outs, quiet catch-up, stale sessions, duplicates and
  failed writes/acks stay silent. Sound is launcher-side within about the 0.5-second bridge poll and requires the
  launcher to stay running. **Its redistribution terms are unverified and no licence is claimed for it; a future
  non-prerelease public release requires clearing redistribution rights or replacing it.**
- **External TrueKeys and download-only mods:** TrueKeys is not downloaded, bundled or installed by Indica; when
  present in the game's folder it is recognized on the next launch. Leonida Motels 0.8.0 and Homestead 0.4.1 are
  download-on-toggle catalog entries, off by default, never bundled and excluded from installer/payload/package;
  Homestead is non-MIT (personal play, backup copies and sharing links/screenshots only), optional Christmas pack
  excluded, preferences never seeded and manual Controller shortcut Off guidance retained.
- **Verification and limits:** offline static package/installer checks, synthetic self-tests, byte-for-byte frozen
  engine/watch parity, source-archive correspondence and checksums are recorded with the release. Not claimed:
  live gameplay, game launch, live installer run/install, audible sound playback, live update-feed validation or
  code signing. Programs and installer carry no code certificate; upstream 1.6.x known problems remain.

## Indica 0.3.3

**Stable release — 26 December 2026 — based on Coroq 1.5.1 — current public stable release; PGO-valid on a fresh profile.** Indica 0.3.3
is the current public stable release on the complete Coroq 1.5.1 base, published on GitHub Releases, mirrored on GTAHub
and offered through the signed stable update feed (`indica-update-stable`). It follows 0.3.2, which remains available and
is superseded by 0.3.3; 0.3.1 remains available and is superseded, and 0.3.0 remains the previous stable release. Release
title is `Indica 0.3.3` only.

### Stable release and PGO

- **Published stable release:** Indica 0.3.3 is available from its published GitHub/GTAHub release and through the signed
  stable update feed in **Settings > Updates**; Indica 0.3.2 remains available and is superseded by 0.3.3.
- **Fresh-profile PGO release:** the 0.3.3 engine is a PGO build from a freshly captured profile
  `engine/pgo/coroq.profdata` (17,813,536 bytes, SHA-256
  `1ec5af7148154a369948b2273bdd39bc6eb96987ce54aee656f25573dd863f04`), captured on two fresh routes (six-zone reference
  route, 9,417 functions; five-zone varied-weather route, 8,513 functions; 47,042 functions in coverage, 9,512 ran,
  `error_count=0`). The strict gate passed: 0 functions without profile data (limit 0), 0 mismatches (limit 0),
  documented `COROQ_PGO_MAX_FUNCTION_KB=1280` override, freshness passed, size guard passed, exit 0. Optimized
  `coroq-engine.exe` is 50,143,232 bytes (47.8 MiB, `.text` 32.58 MiB, 84,024 unwind entries, largest function
  634.4 KiB), SHA-256 `8d035a4fec229a36f703ef191d9e441eda50fa32785007711bdbdd60df8f06e3`; `coroq-watch.exe` 233,984
  bytes, SHA-256 `c46d8cfad89eb98ce571afb5449d31f512489e58396750850ba93fe51a8c9e41`; `PGO-REPORT.txt` 1,042 bytes,
  SHA-256 `b0842e8f9e4d5467ba4a10f0e2dedaf323f1398e41834b91b1754912a6936d90`.
- **Homestead 0.4.1 (download-only):** pinned default OFF and never bundled. The official GTAHub v0.4.1 asset
  `Homestead-0.4.1.zip` is 95,700,570 bytes, SHA-256 `42a37d1b0aec6cae58681b01769cc501409c94f744cea33852c53e9142cac23d`;
  `homestead.dll` is 39,335,424 bytes, SHA-256 `b5181b7a6acae0cbd8afed1ababd906c3ca4740442bf0e24900da1f988a0d1be`;
  `Homestead\` data is 3,429 files / 55,833,948 bytes (extracted total 3,430 files / 95,169,372 bytes, ~90.8 MiB;
  archive ~91.3 MiB). It carries the non-MIT Homestead licence (personal play and sharing links only; `LICENSE.md`
  1,925 bytes from repo tag v0.4.1 is not inside the ZIP) with download-only notice; preserve `CREDITS.md`,
  `THIRD-PARTY.txt` and `README.md`, never modify the DLL, never use the `Homestead.exe` installer/updater path, and
  exclude the optional `Christmas-1.hsp` pack from pins, downloads and bundles. Generated user files, saves,
  preferences, records and disabled states remain untouched. Preference seeding for new Homestead 0.4.1 preferences is
  **not implemented** because the exact supported `homestead-settings.tsv` config token/format (Controller shortcut
  Off and related preference keys) is unverified; set **Settings > General > Controller shortcut > Off** manually to
  avoid the L3 + R3 (LS + RS) conflict with Indica's Caps Lock LS + RS chord.
- **Frozen T1905 candidate record is history only:** the earlier frozen T1905 upload-ready 0.3.3 candidate's PGO record
  and hashes in [PGO evaluation (0.3.3)](#pgo-evaluation-033) are qualified frozen-candidate history/evidence, not this
  release, and must not be presented as its results.
- **Verification and unsigned/live limits:** Homestead suites passed 10/10 (133.15s) and QoL payload tests passed 14/14;
  new launcher binaries are `coroq-desktop.exe` 12,813,824 bytes, SHA-256
  `0f0db08e0c991bf45b953096fe070d7b6a9226b6ac9b20b6a1bd14cde7ef6fae` and `coroq-nvprofile.exe` 131,584 bytes,
  SHA-256 `ded9fbe741950c2fa123c402dd7741f784231c9c90caceaf72c51fe019b577bf`. The unsigned-package and live-validation
  limits disclosed for 0.3.2 remain disclosed; no live gameplay, installer or update-feed validation is claimed for this
  release.

### Key layout and controls (0.3.3)

The separate launcher **Settings > Controls** page and the redundant **Control preset** row are removed. The stock
top **Game settings > Controls > Key layout** row is the control layout control, a two-segment slider labelled
**Indica** (default) and **Modern** in all nine languages in both the launcher and F10. **Indica** is the stock
Coroq 1.5.1 **Action game** layout with only these shared and per-context changes:

- `[keys] Walk = "LAlt"`, `DpadDown = "Down, Z"`, `LS = "LShift, CapsLock"`, `RS = "C, CapsLock"`
- `[on_foot] walk_scale = 0.4`
- `[keys.vehicle] RB = "Mouse1, Q"` and `[keys.boat] RB = "Mouse1, Q"`
- `[mouse] enabled = true`

**Modern** uses the unmodified stock Coroq 1.5.1 **Action game** defaults. Choosing either applies it at once; the
row shows **Custom** when keys match neither layout. There is no Sprint helper, no `sprint_mode` write, no A, X or B
override and no other change. Caps Lock on LS and RS forms the L3 + R3 chord (slow-motion aim and on-foot scan); Q
selects the next station on RB in vehicles and boats while Mouse1 remains; Z remains the second D-pad Down key while
the stock Down arrow stays. A new installation uses the Indica layout as its effective default without writing an
overlay; existing users' overlays are not silently rewritten. Saved keybind profile data, backups/customizations, stock
per-game controls and F10 editing, context, controller, TrueKeys, reset, import/export, conflict handling and
backups are preserved in storage; the per-device profile UI is not shown in this follow-up.

### Sidebar and shader leaf (0.3.3)

The settings sidebar removes only the bottom **Ultrawide** and **Ultrawide Max** shortcuts; presets, display
controls, **Guide** and **Reset** remain. The launcher rail replaces the missing flame glyph with the original Indica
leaf, animated from cold (needs preparation) through real-progress thawing to ready, with paused/stopped frozen and
truthful error/unknown/multiple-game states. Tooltips and accessibility use real shader states, never invented
percentages, and reduced motion is respected.

### QoL OFF means not loaded (0.3.3)

Every QoL row is enforced as OFF = NOT LOADED:

- Disabled live plugins (Fair Races, Kerosene, Spotify Radio including `.asi`, config and data) are parked outside
  `qol\live` in `%LOCALAPPDATA%\Indica\qol\parked` and restored only when toggled ON, so `qol\live` contains only
  enabled plugin files.
- ViceHook and its adapter are exposed and loaded only when an enabled live plugin needs them.
- Seed copy-if-absent and the enabled-row repair and reconciliation pass at startup and refresh handle only enabled rows and never re-seed or restore disabled plugin files into
  `qol\live`.
- Native mods (Leonida Motels, Homestead) and Discord presence run only when enabled, healthy and installed.
- Download-on-toggle never downloads while OFF; `COROQ_QOL_MODS` and `COROQ_LOAD_DLLS` include only enabled entries.
- The 0.3.2 QoL store migrates on the next normal launch or refresh; safe or no-mods launches leave the store untouched.
  Damaged or missing parked files fail closed, and backups and health state are preserved.

### First-run graphics preset picker (0.3.3)

The first-run graphics step offers Indica's curated six presets in order: Series S, Series X, PS5 Pro, Ultra,
Ultrawide and Ultrawide Max. These are the same values as Game settings and F10; skipping keeps Ultra, marked for this
PC.

### Launcher taskbar identity (0.3.3)

On 0.3.2 the running launcher's taskbar button took the Grand Theft Auto VI game shortcut identity and icon because
Windows associated `coroq-desktop.exe` with the game shortcut (the only shortcut targeting `coroq-desktop.exe` was the
game shortcut with the VI icon). In 0.3.3 `coroq-desktop.exe` sets an explicit taskbar AppUserModelID
(`PoeticInsanity.Indica.Launcher`) so its taskbar button and window show the Indica title and leaf icon, not the game
shortcut identity.

The GTA VI icon remains on the actual game window (`coroq-engine.exe` executable and window resource) and on GTA VI
game shortcuts: desktop, Start menu and Steam shortcuts, embedded `game.ico` and the shortcut icon cache
(`%APPDATA%\Indica\shortcuts`); existing installed game shortcuts and the cache keep the GTA VI game icon on update or
launch. Only the Indica launcher's own identity stays the Indica leaf: `Indica.exe`, `coroq-desktop.exe` executable,
window, tray and taskbar button, launcher shortcuts, `coroq-cli.exe`, `coroq-nvprofile.exe`, setup and uninstaller; no
GTA VI icon is used for the launcher executable, executable icon, window, tray, taskbar button or launcher shortcuts,
while the embedded `game.ico` remains only as the source for GTA VI game shortcut icons. Current 0.3.2 installs keep
the old taskbar behavior; the fix lands in 0.3.3.

## Making a release

> [!NOTE]
> Indica 0.3.3 was published as the current public stable release on 26 December 2026 from the approved frozen sources,
> fresh profile and launcher binaries (engine `8d035a4f…`, path-remapped from the frozen sources, and launcher
> `0f0db08e…`). The steps below are the release procedure used for 0.3.3 and later releases; no live gameplay, installer
> or update-feed validation has been claimed for 0.3.3.

1. **Freeze and version.** Take in what the release holds; set the Indica display/semantic/numeric versions consistently
   and update the notes. For the 0.3.3 Option A PGO release (following the frozen T1905 candidate convention), engine workspace and crate package metadata stay `0.3.1`
   solely for profile symbol compatibility (`engine/Cargo.toml` and `engine/Cargo.lock` byte-identical to the 0.3.1
   baseline), while the engine's user-visible display and version resource, launcher, CLI, installer and setup are
   `0.3.3`.
2. **Build and check.** Build the engine and launcher, run the project checks and self-tests, and build the portable
   package, `IndicaSetup.exe` (and `Indica-Setup-<version>.exe` when the release naming uses it). A final 0.3.3
   release package carries the same pinned `qol/` folder from the 0.3.1 payload set cache as 0.3.2 (see the historical
   [Bundled QoL payloads (0.3.1 payload set, carried by 0.3.2)](#bundled-qol-payloads-031-payload-set-carried-by-032)); packaging fails closed when the cache is absent or any
   pinned byte differs.
3. **Release tree.** Assemble the complete Indica release tree for the version (0.3.0 used the Coroq 1.5.0 base;
   0.3.1, its 0.3.2 hotfix and 0.3.3 use the Coroq 1.5.1 base) and write its `indica-files.json` manifest: every release file with its
   SHA-256, and the manifest listing every file including itself. The tree must contain every pinned
   NVIDIA Streamline runtime file from `launcher/scripts/package_windows.py`, including the external
   `native/streamline/nvngx_dlssnr.dll` (266,424,944 bytes, SHA-256
   `2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f`), and the verified `qol/` folder
   (`qol/manifest.json` plus 258 files, 27,695,222 bytes before the manifest). `scripts/release_tree.py` and
   `scripts/package_windows.py` refuse to list or package a tree when a pinned Streamline file or any pinned QoL file
   is missing or changed.
4. **Signed update payload.** Build the full update payload from that complete release tree, with a parity report
   for the parity audit and PGO evaluation:

   ```powershell
   python tools/indica-update/build-payload.py --tree <release-tree> `
     --version 0.3.3 --out indica-payload.zip --parity-out parity-0.3.3.json
   ```

   The payload zip contains **every** file of the release tree, including `indica-files.json`, and nothing from a
   user's saves, settings, caches or logs. It is not a stripped or subset package and must never be built from the
   legacy VODKA payload layout. `build-payload.py` refuses a tree that lacks any required Coroq 1.5.x base component/group
   (launcher binaries, engine/watch, `changelog.json`, `RELEASE_NOTES.md`, `LICENSE.txt`, `NOTICE`,
   `THIRD_PARTY.md`, docs incl. mods/script-hooks/CLI/MCP, licenses, runtime, D3D12, shader-replace, FSR, XeSS,
   Streamline including every pinned runtime file such as `native/streamline/nvngx_dlssnr.dll`, manifest, benchmark and
   MFG-unlocker groups), private/user-data paths, a missing/tampered `qol/` folder, or a manifest that does not list
   exactly the tree files with matching SHA-256 values. It fails closed if a pinned Streamline runtime file or QoL
   payload file is missing or differs. The optional `--parity-out` manifest lists every path/size/SHA-256 plus the
   payload, tree and QoL manifest hashes, group counts (including `groups.qol`) and a `qol` summary for the parity audit.
5. **Release assets.** Publish the release at user-approved time with these assets:

   | Asset | Role |
   | --- | --- |
   | `IndicaSetup.exe` | installer and in-place update setup |
   | `Indica-Setup-<version>.exe` | version-named installer copy when used |
   | `Indica-<version>-portable.zip` | portable build |
   | `RELEASE-NOTES.md` | release notes |
   | `indica-payload.zip` | **required by the updater**: signed-feed update payload |

   The updater expects exactly `https://github.com/PoeticInsanity/Indica/releases/download/v<version>/indica-payload.zip`.
   It never falls back to legacy VODKA files, unnamed assets, other repositories or upstream Coroq assets.

   **Release title:** on GitHub, GTAHub and release metadata use only `Indica <version>` (for example `Indica 0.3.2` or
   `Indica 0.3.3`), with no descriptor, subtitle or suffix. Keep the GitHub Stable badge; put scope and descriptive
   details in the release body, not in the title. The release notes heading also stays `# Indica <version>`.

6. **Signed feed (separate approval gate).** After the release assets are live, build `latest.json` with the offline
   signing seed and the signer whose public key matches the launcher's embedded key:

   ```powershell
   python tools/indica-update/build-feed.py --channel stable --version 0.3.3 `
     --build-id <build-id> --payload indica-payload.zip --notes-file <notes.md> `
     --key <seed-hex-file> --signer <indica-feed-signer.exe> --out latest.json
   ```

   Commit only `latest.json` on the matching branch (`indica-update-stable` for stable releases; `indica-update-rc` for prerelease builds). Publish the feed only
   after explicit user approval; preparing it locally does not publish anything.
7. **Verify from a clean client.** On a loopback signed-feed fixture and then the live feed, confirm 0.3.3 shows the right
   version/display text, stages the payload and refuses tampered feeds, wrong channels, upstream 1.x versions, missing
   assets and wrong SHA-256/size.

The legacy `feed-stable`, `feed-experimental` and `feed-releases` branches belong to old 0.1.2/0.2.0 launchers. They must
not be overwritten with Coroq/Indica 1.5.x payloads; the current updater rejects schema-1 feeds.

## Complete-tree payload and parity (no stripped fork)

### Complete NVIDIA DLSS 5 Neural Rendering runtime (0.3.0 release amendment)

The complete 0.3.0 release tree includes the pinned external NVIDIA DLSS 5 Neural Rendering runtime
`native/streamline/nvngx_dlssnr.dll` (266,424,944 bytes, SHA-256
`2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f`), alongside all other pinned Streamline files. The
release-tree, packaging, payload and parity checks require that file and fail closed when any pinned Streamline runtime
file is missing or has a different hash, so an incomplete tree cannot be staged, packaged, listed in a payload or reported
as zero functional cuts.

**Release amendment:** the initial 0.3.0 packages omitted this external runtime file because it is larger than the source
repository's regular file limit. The corrected 0.3.0 release assets, installer, payload and portable archive include the
complete pinned runtime. Engine binaries and the PGO profile are unchanged by this amendment. Parity is evaluated against
the complete Coroq 1.5.0 installation containing this runtime; installed-only Coroq files (Coroq executable and setup,
Coroq manifest, Inno uninstaller data and uninstaller) are accounted for separately from Indica's renamed executables,
setup, manifest, documentation and GPL source archive.

Indica 0.3.0 is complete Coroq 1.5.0 plus additive Indica changes, never a stripped fork. The signed payload and
manifest preserve every functional file/component/runtime/shaders/tools/locales/docs/licenses/script-hook + mod
support/CLI/MCP/save behavior of the Indica 1.5.0 release tree. `indica-files.json`, the signed `indica-payload.zip`,
`UpdateManifest` staging and `FileRepair` use the same complete file inventory: staging copies every changed file and
lists unchanged files with hashes; nothing is filtered by an allowlist. Repair restores missing/changed files named by
that same list. Add-on, script-hook and mod support code/docs remain in the tree.

Intentional differences from upstream 1.5.0 are limited to: brand/names/links/assets/version (`Indica 0.3.0`),
lockup/theme, preset order/Ultrawide/Ultra, Classic/Modern with Walk on Left Alt at 40% in both (presets are opt-in,
fresh installs keep stock controls and pre-Walk layouts show Custom until Classic or Modern is re-selected; the legacy
VODKA-only RightStickMouse bind is absent) and the new 1.5.0 fields preserved, fresh Indica AppData
with Option A isolation (no Coroq/Kelvaroq/VODKA import or modification), this signed updater redirect/signing,
Setup auto-detect/in-place update, and source.zip/GPL docs. Any other missing feature, file, license, locale, doc or
tool is an unintended cut and must fail parity review.

Maintainers own the parity audit and PGO evaluation and should consume the `--parity-out` JSON from `build-payload.py` (all
paths, sizes, SHA-256 values, manifest/payload hashes, file count and group counts) in the release handoff. Do not
publish the payload or feed until the user approves; publication is a separate gate.

The same complete-tree and parity rule applies to Indica 0.3.3 (and the 0.3.2/0.3.1 base it carries) on the Coroq
1.5.1 base: the release tree, manifest, update payload and parity audit preserve every Coroq 1.5.1 file/component
alongside additive Indica changes (including TrueKeys support, 16:10 output, extra frame-rate limit steps 75/90/144, the
Expand all sections switch and all engine, launcher, runtime, locale, docs, licence, script-hook/mod/CLI/MCP and save
behaviour). Indica's curated six-preset lineup (Series S, Series X, PS5 Pro, Ultra, Ultrawide, Ultrawide Max) replaces
the upstream preset list; PS5 Pro is the upstream Coroq 1.5.1-style native 1440p preset (DLAA, fixed 2x frame
generation, 30 FPS cap, Series X console profile, no display override and native 16:9), distinct from Ultrawide; the
upstream "FPS first" and RTX 5090 presets are not offered. The 0.3.0 details and PGO records in this page remain the
0.3.0 release record; the 0.3.2 and 0.3.1 PGO evaluations remain historical in
[PGO evaluation (0.3.2)](#pgo-evaluation-032) and [PGO evaluation (0.3.1)](#pgo-evaluation-031). The fresh-profile PGO
record for the Indica 0.3.3 stable release is in [PGO evaluation (0.3.3)](#pgo-evaluation-033), where the frozen T1905
upload-ready candidate PGO record is kept as that frozen candidate's history/evidence.

### Approved QoL items (0.3.2; Keybind editor corrected since 0.3.1)

All nine approved QoL items are included in 0.3.2. Eight are inherited unchanged from 0.3.1; the Keybind editor item
is included and carries the 0.3.2 hotfix corrections above. No approved item is excluded. God rays, old diagnostics and
render changes remain deferred to separate later review.

| # | Approved QoL item | Status in 0.3.2 |
| --- | --- | --- |
| 1 | Unified add-on manager and QoL Improvements group | Included: hidden add-on store and launcher-only Settings > System QoL Improvements fold with six rows. |
| 2 | Preset library and history | Included: saved presets with hardware notes, persistent Undo across restarts, curated six-preset lineup (Series S, Series X, PS5 Pro, Ultra, Ultrawide, Ultrawide Max) and Ultrawide action. PS5 Pro is the upstream 1.5.1-style native 1440p preset (DLAA, fixed 2x frame generation, 30 FPS cap, Series X console profile, native 16:9 with no display override), distinct from Ultrawide. |
| 3 | Shader Prep screen | Included: dedicated page with live counts, Prepare all, Pause and per-game cards. |
| 4 | Safe launch modes and Stock graphics repair UI | Included: Settings > Safety persisted Safe launch toggle (default off, skips user mods, hooks and QoL add-ons while keeping lists), Stock graphics repair for shared and all games or one game with backups and confirmations, and Restore backup for one target or Shared and all games across shared and game homes with status and partial-failure reporting. |
| 5 | Settings, keybind and plugin backups and rollback | Included: automatic and manual snapshots and atomic rollback for launcher settings, per-game graphics/overlay, saved presets and small QoL/plugin configuration; automatic keys backups. |
| 6 | Keybind editor | Included and corrected in 0.3.2: Settings > Controls editor reads and writes the selected game's controls overlay (`games\<hash>\overlay.toml`; root `overlay.toml` only when no game is selected) with keyboard and mouse and controller sections, key and controller conflict detection (including D-pad and pad labels), My Keybinds, Coroq-style segmented Control preset pill slider with the single **Indica Classic** stop applying on selection and Custom when the overlay does not match (My Keybinds apply and save remain separate rows), stock Action game bindings with `DpadDown = "Down, Z"` added (Space and Enter jump and confirm, R is X, LShift is the stock LS binding; Z is a second D-pad Down key for the map and character wheel while the stock Down arrow remains, GTA V muscle memory), with its only other additions being Walk on Left Alt and 40% walk speed (`on_foot.walk_scale = 0.4`), and no custom A, X, LS or B overrides, no `[keys] Sprint` binding and no `on_foot.sprint_mode` change, Current layout reflecting the match; per-device profiles in `%APPDATA%\Indica\keybinds\profiles.json`, reset, automatic keys backups and TrueKeys/KeysHeld locks; all nine languages. |
| 7 | Ultrawide quick controls and preview | Included: 32:9 quick panel and Indica-drawn safe-area preview on Display. |
| 8 | Performance panel | Included: performance-at-a-glance summary above Performance views plus F9 overlay. |
| 9 | Steam and Quick Play improvements | Included: Steam shortcuts with `--play` and GTA VI icon; Quick Play Continue last save and New game isolated profile. |

### Driving keys (0.3.2)

While at the wheel, the game's native keyboard horn key is **G** and its headlights key is **H**; on a controller,
clicking the left stick is the horn and **B** is the lights. **Indica Classic** keeps the stock **Action game** binding
with **LS** on **LShift**, so **Left Shift** also sounds the horn while driving (with **G** as the native driving key);
no extra binding is added beyond the game's native wheel controls.

### Indica Classic D-pad Down key (0.3.2)

**Indica Classic** keeps the stock **Action game** bindings with `DpadDown = "Down, Z"` added: **Z** is a second
D-pad Down key for the map and character wheel while the stock Down arrow remains (GTA V muscle memory). Its only
other additions are **Walk** on **Left Alt** and 40% walk speed (`on_foot.walk_scale = 0.4`); it writes no custom A,
X, LS or B overrides, no `[keys] Sprint` binding and no `on_foot.sprint_mode` change. Information only, no binding
added: Red Dead Redemption 2 Dead Eye is **Caps Lock** on PC (**L3 + R3** while aiming on a controller); Indica does
not add Caps Lock or slow motion to the preset.

### Bundled QoL payloads (0.3.1 payload set, carried by 0.3.2)

Indica 0.3.2 carries the same bundled QoL payload set introduced in 0.3.1: the approved QoL components offline in the
release tree under `qol/` (`{app}\qol` after install): ViceHook 0.33.0 (`ViceHook.dll`), its signed 0.33.0 Kelvaroq
adapter (`ViceHookKelvaroq.dll`, 193,808 B, SHA-256 `16735793...`), Fair Races 0.4.1 (`FairRaces.asi`/`FairRaces.ini`),
Kerosene 0.14.1-alpha (`Kerosene.asi` + `Kerosene/`) and Spotify Radio 0.3.3 (`vi_radio.asi`, default OFF). `qol/live/`
is one flat runtime folder (ViceHook, adapter, plugins and Kerosene data side by side; no split `bin`/`plugins` folders).
`qol/licenses/` carries all upstream license/notice texts; `qol/manifest.json` is byte-identical to
`tools/indica-qol/qol-manifest.json`.

- **Pinned cache:** binaries are not committed to git. They live in
  `payload-cache\indica-0.3.1-qol\` (`raw/` archives, `qol/` extracted tree, `manifest.json`,
  `retrieval.json`), overridable with `INDICA_QOL_CACHE`. Official Kerosene 0.14.1-alpha, Spotify Radio 0.3.3,
  ViceHook 0.33.0 zip and the 0.33.0 loader zip were re-fetched and verified against the discovery pins; Fair Races
  0.4.1 is the accepted local zip (173,138 B, SHA-256 `17dc19b2...`). `python tools/indica-qol/qol_payload.py
  verify-cache` (or `fetch`, `build-cache`, `summary`) checks every pinned byte and refuses missing/mismatched files.
- **Layout/pins:** 258 files/27,695,222 bytes before the manifest (246 live, 12 license/notice files), plus
  `qol/manifest.json`, so 259 files in the release tree. Seeds: `ViceHook.ini` (`console_key=none`, `reload_key=none`,
  `[updates] check=0`), `Kerosene/settings.ini` (`menu_key=F4` only; every other hotkey and pad binding is `none`, with
  `update_check=0`, `workshop_consent=0`, `workshop_enabled=0`, `workshop_check_start=0` and `workshop_auto_themes=0`;
  upstream would default to F7 on `coroq-engine.exe`, enable extra hotkeys and pad combos, and check updates/Workshop),
  `vi_radio.toml` (`auto_update=false`,
  `auto_update_rc=false`, `controller_skip=false`, `album_art=true`). Excluded: Kerosene's bundled ViceHook 0.27.0,
  its XInput proxy loader, SDL3.dll, update/install scripts; old 0.27 Kelvaroq adapter. `qol_payload.py` hard-refuses
  those hashes and any script/executable in `qol/live/`.
- **Packaging/installer:** `launcher/scripts/package_windows.py` requires the pinned cache (`--qol-cache`) and puts
  `qol/` into the portable package; `launcher/scripts/release_tree.py` and the installer build helpers verify `qol/`
  before writing `indica-files.json` or invoking ISCC. Inno's recursive `[Files]` copies `qol/` to `{app}\qol`; the
  manifest-driven uninstall/update handles it. Raw payload is 27.69 MB; compressed estimate is ~8.1 MB (LZMA
  per-file) to ~10.36 MB (deflate-9), so the installer/backend/payload grows roughly 8-10 MB (exact size measured in
  the release build).
- **Launcher manifest contract:** `qol/manifest.json` records `tree_root`/`install_root` `qol`, `install_path`
  `{app}\qol`, `live_root` `qol/live`, `launcher_seed.target` `%LOCALAPPDATA%\Indica\qol\live`, seed-if-absent policy,
  `defaults` (Fair Races/Kerosene/Discord ON, Spotify OFF), component/license metadata and every file hash. The
  launcher seeds the hidden store without overwriting user settings and composes the flat live folder as the managed
  QoL layer; the QoL files never appear in the Mods tab. The launcher's per-game Settings > System page shows the six
  QoL Improvements rows (Fair Races, Kerosene, Spotify Radio, Discord presence, Leonida Motels and Homestead) above
  DLC and add-ons, in all nine languages; the fold is launcher-only and is not shown in the in-game F10 overlay.
- **Download-on-toggle catalog (not bundled):** `qol/manifest.json` also carries text-only `download_only` entries
  for **Leonida Motels 0.8.0** and **Homestead 0.4.1** (default OFF; official asset URLs, sizes, pinned SHA-256,
  license/credit terms, and UI/offline/error requirements) and `native_store`
  `%LOCALAPPDATA%\Indica\qol\native` (`Motels.dll` + `Motels.ini` sidecar; `homestead.dll` + `Homestead\` with 3,429
  data files / 55,833,948 bytes; `qol\live` stays bundled-only). Homestead 0.4.1 pins the official GTAHub v0.4.1 asset
  `Homestead-0.4.1.zip` (95,700,570 bytes, SHA-256
  `42a37d1b0aec6cae58681b01769cc501409c94f744cea33852c53e9142cac23d`), `homestead.dll` (39,335,424 bytes, SHA-256
  `b5181b7a6acae0cbd8afed1ababd906c3ca4740442bf0e24900da1f988a0d1be`), and the non-MIT Homestead licence (personal play
  and share links only; `LICENSE.md` 1,925 bytes at official repo tag v0.4.1 is not inside the ZIP) with download-only
  notice. The optional `Christmas-1.hsp` pack is excluded from pins, downloads and bundles; generated user files,
  saves, preferences, records and disabled states are preserved, and preference seeding is not implemented (set
  **Settings > General > Controller shortcut > Off** manually to avoid the L3 + R3 conflict with Indica's Caps Lock
  LS + RS chord). Both entries carry restrictive licenses (Motels all rights reserved; Homestead personal play and
  share-links only): download only from the exact official releases, never bundle, mirror, cache or rehost.
  The launcher's download-on-toggle verifies archive size
  and SHA-256, rejects unsafe archive entries and verifies runtime pins before atomic install; files are never placed
  in `qol\live`. **Garage Homestead Add-on 0.6** is parked in `parked_addons` (not included, not offered, not an
  approved download entry; it requires a third-party script loader and runtime that Indica does not ship).
- **Engine loading:** `mods.rs` loads hidden native QoL mods through `COROQ_QOL_MODS` (separate from `COROQ_MODS`,
  basenames only, resolved only under `%LOCALAPPDATA%\Indica\qol\native`, missing/invalid entries logged without
  failing startup, duplicates refused); user mods load first, then QoL native mods, then host callbacks. QoL live
  rows that clash with a user hook name are suppressed while the warning stays visible.
- **Validation:** `tools/indica-qol/test_qol_payload.py` (14 tests passed) covers pinned cache/layout/seeds/licenses,
  no-0.27/script refusals, package/installer/payload integration (including `groups.qol` and manifest hash), the
  Homestead 0.4.1 pins/licence/optional-pack exclusion and asserts download-only and parked artifacts never enter the
  bundled manifest, cache, portable package, release tree, installer or payload. The launcher store, download, conflict
  and UI tests live in `QolUiChecks.cs` (Homestead suites passed 10/10 in 133.15s); engine native-load tests live in
  `mods.rs`. Live validation of ViceHook 0.33.0 and its adapter, Fair Races 0.4.1, Kerosene 0.14.1-alpha, Spotify
  Radio 0.3.3 under Coroq 1.5.1, and of the download-only Motels and Homestead 0.4.1 mods via the native store, was not
  run in game and remains a user-approved live test window; see `tools/indica-qol/DOWNLOAD_ONLY.md`.

## PGO evaluation (0.3.3)

**PGO gate for the Indica 0.3.3 stable release: passed on a fresh profile.** The published 0.3.3 release is a PGO build
from a freshly captured profile `engine/pgo/coroq.profdata` (17,813,536 bytes, SHA-256
`1ec5af7148154a369948b2273bdd39bc6eb96987ce54aee656f25573dd863f04`). Two fresh capture routes ran with `error_count=0`:
the six-zone reference route (9,417 functions) and the five-zone varied-weather route (8,513 functions); the merged
profile covered 47,042 functions, of which 9,512 ran. Under Option A, the engine workspace and crate package metadata
stay `0.3.1` solely for PGO profile symbol compatibility (`engine/Cargo.toml` and `engine/Cargo.lock` byte-identical to
the 0.3.1 baseline), while the engine user-visible display and version resource, launcher, CLI, installer and setup are
`0.3.3`.

The optimized build's strict gate passed with 0 functions without profile data (limit 0), 0 mismatches (limit 0), the
documented `COROQ_PGO_MAX_FUNCTION_KB=1280` override, freshness passed, size guard passed, and exit 0. The optimized
engine is 50,143,232 bytes (47.8 MiB; `.text` 32.58 MiB; 84,024 unwind entries; largest function 634.4 KiB). Release
binaries (fresh-profile PGO, published 0.3.3 stable release):

- `native/coroq-engine.exe` - 50,143,232 bytes, SHA-256 `8d035a4fec229a36f703ef191d9e441eda50fa32785007711bdbdd60df8f06e3`
- `native/coroq-watch.exe` - 233,984 bytes, SHA-256 `c46d8cfad89eb98ce571afb5449d31f512489e58396750850ba93fe51a8c9e41`
- `PGO-REPORT.txt` - 1,042 bytes, SHA-256 `b0842e8f9e4d5467ba4a10f0e2dedaf323f1398e41834b91b1754912a6936d90`

New launcher binaries for the release: `coroq-desktop.exe` 12,813,824 bytes, SHA-256
`0f0db08e0c991bf45b953096fe070d7b6a9226b6ac9b20b6a1bd14cde7ef6fae`; `coroq-nvprofile.exe` 131,584 bytes, SHA-256
`ded9fbe741950c2fa123c402dd7741f784231c9c90caceaf72c51fe019b577bf`. Homestead suites passed 10/10 in 133.15s and the
QoL payload tests passed 14/14. No live gameplay, installer or update-feed validation, and no live in-game hardware
benchmark, was run for this release; Indica 0.3.3 is the current public stable release, released 26 December 2026, and
0.3.2 remains available and is superseded by 0.3.3.

### Frozen T1905 upload-ready candidate record (historical)

> [!IMPORTANT]
> **Frozen T1905 upload-ready 0.3.3 candidate record (historical) — NOT the published 0.3.3 release above.**
> The record below is the earlier frozen T1905 upload-ready candidate's existing-profile PGO evidence only and must not
> be presented as the 0.3.3 release's results.

**PGO gate for the frozen T1905 candidate: passed (existing-profile rebuild under Option A).** The frozen T1905
upload-ready 0.3.3 candidate reuses the unchanged 0.3.1 profile `engine/pgo/coroq.profdata` (17,768,608 bytes, SHA-256
`64D1E3EFF139D6FA2DEA35E678E95555CD50B4D91C2464F99B6A43E2D3C38BA8`; recorded on frozen engine code
`13e128421dd368aca04855be526038d713f7977e`, Coroq 1.5.1 base) with no recapture. Under Option A, that frozen
candidate's engine workspace and crate package metadata stay `0.3.1` solely for PGO profile symbol compatibility
(`engine/Cargo.toml` and `engine/Cargo.lock` are byte-identical to the 0.3.1 baseline), while its engine user-visible
display and version resource are `0.3.3` (PE resource `0.3.3`, crate metadata `0.3.1`); its launcher, CLI, installer and
setup are `0.3.3`.

The frozen candidate's rebuild ran the upstream `engine/pgo/build.sh` existing-profile gate with
`COROQ_PGO_MAX_MISSING=0`, `COROQ_PGO_MAX_MISMATCH=0` and the documented `COROQ_PGO_MAX_FUNCTION_KB=1280` override; the
original default-1024 KiB refusal at 1066.2 KiB remains carried evidence for the same profile. That build exited 0 and
the gate passed: **0 functions without profile data** (limit 0), **0 mismatched** (limit 0), freshness gate passed,
`.text` 31.06 MiB to 31.06 MiB (+0.0%) against the previous 0.3.2 engine
(`7c6429ce0bcda856b497e7e8a8509b6fc4995c06486cbe449d4d91fbcf5af01c`), largest function 1066.2 KiB and size guard passed
(no function over 1280 KiB). Frozen T1905 candidate binaries (historical; **not this release**):

- `native/coroq-engine.exe` - 48,416,256 bytes, SHA-256 `0b502b9c54154c0fe230a7dd29542c6e1eebd03ecbb365ea7847dd4ddbb4ee50`
- `native/coroq-watch.exe` - 233,984 bytes, SHA-256 `5ae44f44db935d147d8bb6d7d247b95bfa494494db01c73345d5d7f0ad697cef`
- `PGO-REPORT.txt` - 1,148 bytes, SHA-256 `280a5dc7ec3a1ac240ce70ec61b9b6587c12e7ad71a3004f0e87e2680be9d9c1`

No live hardware in-game benchmark was run for that frozen candidate either. The complete 0.3.2 PGO record follows below
unchanged as history (0.3.2 engine `7c6429ce0bcda856b497e7e8a8509b6fc4995c06486cbe449d4d91fbcf5af01c`, watch
`33c34d8049e19024b0784c352a9d0fea7d48b21dc39bbbc777c9f52445994e58`, `PGO-REPORT.txt` 1,143 bytes
`9d002815411fae2e69025bf2a7fae4e690aad7e23259ceebd87230c52ca08f0e`).

## PGO evaluation (0.3.2)

**PGO gate: passed for Indica 0.3.2 (existing-profile rebuild under Option A).** Indica 0.3.2 reuses the unchanged
0.3.1 profile `engine/pgo/coroq.profdata` (17,768,608 bytes, SHA-256
`64D1E3EFF139D6FA2DEA35E678E95555CD50B4D91C2464F99B6A43E2D3C38BA8`; recorded on frozen engine code
`13e128421dd368aca04855be526038d713f7977e`, Coroq 1.5.1 base) with no recapture. Under Option A, the engine workspace
and crate package metadata stay `0.3.1` solely for PGO profile symbol compatibility (`engine/Cargo.toml` and
`engine/Cargo.lock` are byte-identical to the 0.3.1 baseline), while the engine's user-visible display and version
resource are `0.3.2` (PE resource `0.3.2`, crate metadata `0.3.1`); the launcher, CLI, installer and setup are `0.3.2`.

The 0.3.2 rebuild ran the upstream `engine/pgo/build.sh` existing-profile gate with `COROQ_PGO_MAX_MISSING=0`,
`COROQ_PGO_MAX_MISMATCH=0` and the documented `COROQ_PGO_MAX_FUNCTION_KB=1280` override; the original default-1024 KiB
refusal at 1066.2 KiB remains carried evidence for the same profile. The build exited 0 and the gate passed:
**0 functions without profile data** (limit 0), **0 mismatched** (limit 0), freshness gate passed, `.text` 31.06 MiB
to 31.06 MiB (+0.0%) against the previous 0.3.1 engine
(`9cb0e3fb5201097d69b3c0238d8d50f0abbfe2c29ac510e660d85b3af3758050`), largest function 1066.2 KiB and size guard passed
(no function over 1280 KiB). Shipped 0.3.2 binaries (new hashes; display/version `0.3.2`, PE resource `0.3.2`, crate
metadata `0.3.1`):

- `native/coroq-engine.exe` - 48,416,256 bytes, SHA-256 `7c6429ce0bcda856b497e7e8a8509b6fc4995c06486cbe449d4d91fbcf5af01c`
- `native/coroq-watch.exe` - 233,984 bytes, SHA-256 `33c34d8049e19024b0784c352a9d0fea7d48b21dc39bbbc777c9f52445994e58`
- `PGO-REPORT.txt` - 1,143 bytes, SHA-256 `9d002815411fae2e69025bf2a7fae4e690aad7e23259ceebd87230c52ca08f0e`

No live manual in-game benchmark was run for 0.3.2; the reused profile was recorded for 0.3.1 and all engine gates
passed under the documented override. The complete 0.3.1 profile capture and gate record follows below unchanged as
history (0.3.1 engine `9cb0e3fb5201097d69b3c0238d8d50f0abbfe2c29ac510e660d85b3af3758050`, watch
`227064aa51130da046341a50d27d92285df7ac9a7ddafba7be6628010ded2bea`, `PGO-REPORT.txt` 1,152 bytes).

## PGO evaluation (0.3.1)

**PGO gate: passed for Indica 0.3.1 (with documented size-limit override).** The shipped `engine/pgo/coroq.profdata` was recorded on the frozen final
Indica 0.3.1 engine (engine code frozen at commit `13e128421dd368aca04855be526038d713f7977e`, Coroq 1.5.1 base; no engine code edits
followed). Two unattended automated benchmark captures were run with the instrumented build: the default six-zone
`virage-reference` route and the five-zone `varied-weather-1` route. Both completed with zero route errors and were
merged equal-weight (`--weighted-input=1` for each) into `engine/pgo/coroq.profdata`: 17,768,608 bytes, SHA-256
`64D1E3EFF139D6FA2DEA35E678E95555CD50B4D91C2464F99B6A43E2D3C38BA8`. The merged profile holds 47035 functions, with 7366 functions covered during training
(primary 7336, weather 7162; 204 and 30 unique to each route; 7132 shared).

The same profile was reused unchanged across the PS5 Pro contract/test-only rebuild (no recapture). The original
capture gates passed; with the default 1024 KiB per-function size limit, the largest function
(`coroq_gpu::submission::draw::State::bind_all`, `engine/crates/coroq-gpu/src/submission/draw/bind.rs:213`) measured
1066.2 KiB and the default size guard refused the build. The upstream build script's documented override
`COROQ_PGO_MAX_FUNCTION_KB=1280` was used. The final existing-profile rebuild ran `engine/pgo/build.sh` with
`COROQ_PGO_MAX_MISSING=0`, `COROQ_PGO_MAX_MISMATCH=0` and `COROQ_PGO_MAX_FUNCTION_KB=1280`; its `PGO-REPORT.txt`
(1,152 bytes, SHA-256 `28acd2cbff85e95062d09751494da9d3410f9abdacb74f1286689b854ea742c0`) records **0 functions without
profile data** (limit 0), **0 mismatched** (limit 0), freshness gate passed, `.text` growth 31.06 MiB to 31.06 MiB
(+0.0%) against the previous build, largest function 1066.2 KiB and size guard passed (no function over 1280 KiB).
No engine code or profile was altered for the rebuild or size guard; the override is recorded here for audit. The
resulting non-instrumented engine is 48,416,256 bytes (46.2 MiB), `.text` 31.06 MiB, largest function 1066.2 KiB.
Shipped binaries:

- `native/coroq-engine.exe` - 48416256 bytes, SHA-256 `9cb0e3fb5201097d69b3c0238d8d50f0abbfe2c29ac510e660d85b3af3758050`
- `native/coroq-watch.exe` - 233984 bytes, SHA-256 `227064aa51130da046341a50d27d92285df7ac9a7ddafba7be6628010ded2bea`

No live manual in-game benchmark was run for this release; the profile was recorded by the automated benchmark routes
above and all engine gates passed (the per-function size-limit override is disclosed above). The Indica 0.3.0 PGO record remains below for the 0.3.0 release.

## PGO evaluation (stable)

**PGO restoration gate: passed for Indica 0.3.0.** The shipped `engine/pgo/coroq.profdata` was recorded on the frozen
final Indica 0.3.0 engine (engine code and version frozen at commit
`03c13ba9d795ca3719defb1672dde67924ad3312`; no engine edits followed). Two unattended automated benchmark captures were
run with the instrumented build: the default six-zone reference route and the five-zone varied-weather route. Both
completed with zero route errors. Their profiles were merged equal-weight (`--weighted-input=1` for each) into
`engine/pgo/coroq.profdata`: 17,195,824 bytes, SHA-256
`1136818A3E3454DD99CC7C28AEB41A86741CE430C052195668D5654873B9C47D`, 45,626 functions, with 7,234 functions covered
during training. The lower covered-function count than the RC2 handoff's 8,227 is recorded as measured; all route proofs
and gates passed. Recording raw profiles emitted the same non-fatal padding/bad-magic warnings seen in the accepted RC2
capture; both per-run profiles merged cleanly and the route logs reported zero errors.

The unchanged `engine/pgo/build.sh` then built the non-instrumented profile-use engine with
`COROQ_PGO_MAX_TEXT_GROWTH_PCT=0` against the previous profile-use build as baseline. Its report records **0 functions
without profile data** (limit 499), **0 mismatched** (limit 5), freshness gate passed, and size guard passed: engine
45,677,056 bytes (43.6 MiB), `.text` 29.15 MiB against the 29.50 MiB baseline (-1.2%), 78,381 unwind entries, largest
function 274.0 KiB (baseline 470.7 KiB; limit 1024 KiB). Shipped binaries:

- `native/coroq-engine.exe` - 45,677,056 bytes, SHA-256
  `3fe5e62e902d9b87c8c8e94b390f9163f97abd805ff28f8be7797ec4e7dfa40a`
- `native/coroq-watch.exe` - 233,984 bytes, SHA-256
  `6051ebaddd1ba74895d91e4c9c17c76fa460d025e7451d3e37b7a458ad66bf7a`

No live manual in-game benchmark was run for this release; the profile was recorded by the automated benchmark routes
above and all engine gates passed. The 0.3.0 results here remain the recorded PGO evaluation for the 0.3.0 release;
no new Indica PGO evaluation is recorded for the 0.3.1 engine on the Coroq 1.5.1 base.

## PGO evaluation (RC2)

The shipped upstream profile `engine/pgo/coroq.profdata` (SHA-256
`F7946B7030299ED21B120805F9E55B49D44BE37912340D23E37260CE2EC57607`) cannot be applied to a reproducible build of this
source tree. The profile was recorded with different Cargo unit metadata/crate hashes: a `-Cprofile-use` build reports
37,795 functions without profile data and 0 mismatched, and `engine/pgo/build.sh`'s freshness gate refuses (limit 499).
A clean stock Coroq 1.5.0 baseline control (commit `1310262253fb54141a884a5586e1d89a81fd2211`, separate
`CARGO_TARGET_DIR`, unchanged `engine/pgo/build.sh` and profile) refused with the same 37,795 missing / 0 mismatched
counts. Path remapping and crate-version pinning do not change rustc's crate hashes, and re-recording a profile needs
live game runs outside this build environment. RC2 therefore ships a normal non-PGO release engine with no PGO label
or artifact. Upstream `engine/pgo/README.md` warns that a non-PGO engine may run 20–25% slower on affected paths, and no
live in-game benchmark was run for this candidate. Engine crates use `0.3.0-rc.2` (`0.3.0 RC.2` display). The refusal
reports and logs are kept in the RC2 evidence/handoff.

**PGO restoration gate for RC2: restored and verified.** For the RC2 handoff, a matching profile was recorded on the
frozen final Indica engine and verified with the unchanged upstream `build.sh` gates after merge; the original refusal
counts above are kept as the upstream-profile evaluation record. The stable 0.3.0 recapture supersedes this profile and
is recorded in [PGO evaluation (stable)](#pgo-evaluation-stable).

### Restored profile (RC2 handoff)

For the RC2 handoff, `engine/pgo/coroq.profdata` was a profile recorded on the frozen final Indica engine (engine code
unchanged from `83212389`) using two automated benchmark routes: the default six-zone reference route and the
five-zone varied-weather route. The merged profile is 17,211,448 bytes, SHA-256
`3F2E9A9B5AD55A573AA301F774B528239C7E52ABCB8F5DC2E9944FCC5BBED401`, contains 45,626 functions (748,372 blocks) and
covers 8,227 functions during training. The unchanged `engine/pgo/build.sh` freshness gate reports **0 functions
without profile data** (limit 499) and **0 mismatched** (limit 5); its size guard passes (43.9 MiB engine, 29.50 MiB
`.text`, 78,773 unwind entries, largest function 470.7 KiB against the 1024 KiB limit, and 0.0% `.text` growth against
the prior optimized build). The resulting PGO engine and watch program are non-instrumented profile-use builds.

## Update assets and roles

- **`IndicaSetup.exe` / `Indica-Setup-<version>.exe`** are for manual installation and the in-place update path
  (including the RC1/RC2 migration). The launcher never silently downloads or runs an installer.
- **`Indica-<version>-portable.zip`** and **`RELEASE-NOTES.md`** are human-facing release assets.
- **`indica-payload.zip`** is the only file the updater downloads as an update, and only after verifying the signed
  `latest.json`. Its role is to carry the complete Indica release tree (not just old VODKA-managed files).
- A missing, mismatched, wrongly named or unsigned asset fails closed with an Indica error; nothing is staged.

## The signed update feed

`latest.json` uses schema 2 with exactly these fields:

`schema` (2), `channel`, `version`, `build_id`, `published`, `notes`, `payload_url`, `payload_sha256`, `payload_size`,
`signature`.

Feed URLs:

- `https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-stable/latest.json`
- `https://raw.githubusercontent.com/PoeticInsanity/Indica/indica-update-rc/latest.json`

The signer signs this complete canonical UTF-8 message (all non-signature fields, total order):

```text
indica-update-v2
{schema}
{channel}
{version}
{build_id}
{published}
{payload_url}
{payload_sha256}
{payload_size}
{notes}
```

The launcher embeds only this Ed25519 public key:

`df891c2727a8a82d8253a4b4d0a961e536be6f2068b2d571a164a3cce1078edd`

The private seed is never in the repository, build, launcher or logs. Feed bodies are limited to 64 KiB, decoded as strict
UTF-8 (no BOM), and parsed by a strict flat reader that rejects duplicate, unknown or missing fields, wrong types,
leading-zero/trailing data, malformed escapes and unpaired surrogates. The Ed25519 signature is verified over the
canonical bytes before the version, channel, SHA-256, size or URL is trusted. `payload_url` must be the exact HTTPS
GitHub Indica release download URL above, with no userinfo, query string, fragment, odd port or other host.

Feed reads follow no redirects. Payload downloads allow at most one redirect from that exact GitHub URL to a GitHub asset
host (`release-assets.githubusercontent.com` or `objects.githubusercontent.com`, HTTPS, default port, no userinfo); a
second redirect or any other host is refused. The downloaded payload must match the signed `payload_size` exactly and its
`payload_sha256` before staging begins.

Local testing uses only `http://127.0.0.1:<port>/...` loopback feeds/payloads and an in-process test key under the
self-test runner. The environment override `COROQ_UPDATE_SOURCE` accepts only a loopback test URL or an exact allowlisted
Indica feed URL; any other value turns updates off instead of falling back to another forge, GitHub API, raw branch or
mirror. `COROQ_UPDATE_MIRROR`/`COROQ_UPDATE_ATTACHED` and all upstream Forgejo/Coroq endpoints are removed.

## How the launcher updates

The launcher checks the signed feed for its channel at start, every 10 minutes and when its window comes back (at most
once a minute). HTTP 429/503 answers are respected via `Retry-After` (up to twelve hours). A valid signed feed is only
offered when its semantic version is newer than the running version (for example `0.3.0-rc.2` > `0.3.0-rc.1`, or
`0.3.0` > `0.3.0-rc.2` when the stable channel is selected); older or equal versions are reported up to date, never
downgraded.

Downloaded payloads are staged by the existing transaction system (`UpdateStore`/`Updater`/`KeptVersion`, 1.5.x
base):

- the full payload zip is validated (safe paths, no duplicates, exact `indica-files.json` inventory, size limits);
- only files that differ are staged; unchanged files are not copied;
- files removed from the managed release tree are retired except the setup/uninstaller, which is preserved;
- the staged manifest, backup and record are written under `%LOCALAPPDATA%\Indica\updates` and the installation's own
  Indica backup markers (`.indica-*`), then applied on restart by the helper;
- the new launcher must open and confirm; failure rolls back to the previous version and reports the reason;
- settings, saves, library, shader cache and user data are untouched, and no Coroq/Kelvaroq/VODKA folders are read or
  imported (Option A).

The previous version is kept beside the installation for **Go back**, checked against the signed manifest upon return.
The current updater intentionally downloads a full signed payload rather than the old unsigned small-update or mirror
fallbacks.

## Stable updater gate (0.3.0)

Publication of stable 0.3.0 is gated on strict signed-update separation and verification:

- Stable 0.3.0 builds default to the `stable` channel, read only the exact signed `indica-update-stable` feed and accept
  only a non-prerelease stable version; an explicit RC choice is preserved. Prerelease builds keep defaulting to `rc`.
- Signed feeds are parsed only after Ed25519 verification with the embedded Indica public key. Wrong-channel feeds,
  upstream Coroq 1.x versions, tampered signatures, tampered payloads, wrong size/SHA-256, legacy schema-1 feeds and
  unsigned feeds fail closed before staging; no test or release path falls back to an upstream Coroq feed, mirror or
  GitHub API.
- Automated updater coverage runs on loopback-only fixtures for stable 0.3.0: default channel and UI selection, exact
  stable feed/payload allowlist, available detection, download progress/size/SHA-256, staging, apply/confirm,
  current-version no-op, tampered payload/signature refusal and wrong-channel refusal.
- A production-key signed stable fixture (channel `stable`, version `0.3.0`, final payload size/SHA-256, loopback payload
  URL) is run against the final stable binary with the production public key embedded in the launcher before
  publication. The fixture is signed outside the build tree; the private seed is never in the repository, build,
  launcher or logs.
- Setup/update simulations cover RC1 -> stable (release page/in-place setup; RC1's automatic updater stays off by
  design), RC2 -> stable (in-place setup and, once published, the signed stable feed with the stable channel selected),
  rollback and preservation of user files and decoys.

The final gate results and evidence hashes are recorded in the 0.3.0 release handoff.

### 0.3.0 verification notes

- OpenCode MCP support was verified through isolated configuration install/uninstall/refusal tests and the Rust/C#
  client and MCP test suites; a live OpenCode handshake or window launch was not executed for this release.
- The approved GTA VI game artwork is embedded as a 9-size RGBA ICO (16, 20, 24, 32, 40, 48, 64, 128 and 256 px) for
  the engine, watcher and fallback shortcut icon. Lanczos resampling leaves four corner pixels with alpha 1-4 in the
  20 px entry (1, 2, 0, 4) and the 24 px entry (3, 4, 0, 1); the other seven entries have zero corner alpha. This was
  reviewed and accepted as non-blocking; the engine and ICO remained frozen after that review.
- The user's pre-existing RC2 test staging folder (`indica-coroq-rc2-20261224T1719`) was left untouched; capture, build
  and tests used separate test-only working packages.

## Repair

**Repair** uses the same signed feed for the running version. It verifies the feed signature and that the feed offers the
exact installed version, downloads the signed payload with the same size/SHA-256 checks, replaces only missing or changed
files named by the installed manifest, and otherwise does nothing. If the feed offers only a different version, or a
signature/hash/size fails, repair fails closed and offers the Indica release page; it never contacts the upstream Coroq
forge, GitHub API, raw branch or an unsigned mirror.

## Published RC1 audit and RC2 migration

`Indica 0.3.0 RC.1` (published `v0.3.0-rc.1`) is based on Coroq 1.4.2 with the old launcher. Its `UpdateSource.Default`
is the empty string, so its default updater is **off**: RC1 does not check any update feed and cannot reach RC2 by itself.
The only way RC1's updater could be exercised was the `COROQ_UPDATE_SOURCE` environment override in a test, which allowed
an arbitrary HTTPS URL (an unacceptable release override and removed in RC2). RC1 users must therefore move to stable
0.3.0 (or the RC2 test build) manually through the release page/README/site notice, the in-place installer, or a fresh
portable extract; there is no automatic RC1 -> RC2 or RC1 -> stable update path. The old
`feed-stable`/`feed-experimental` branches stay untouched for legacy 0.1.2/0.2.0 launchers.

RC2 upgrades from `0.3.0-rc.1` to `0.3.0-rc.2` when its signed `indica-update-rc` feed is published, using semantic
prerelease ordering (not numeric `0.3.0.0` equality). Tests simulate that path through the real signed-feed parser,
staging and transaction code with loopback feeds; actual RC1 client auto-update stays impossible by design.

For stable `0.3.0`, RC2 can move through the in-place setup or, once the signed stable feed is published, through the
updater with the stable channel selected. RC2's test build defaults to `rc`, so the user selects `stable` for that
path; tests simulate RC2 (`0.3.0-rc.2`) -> stable `0.3.0` staging, apply, rollback and user-file preservation through
the real signed-feed parser and transaction code with loopback fixtures.

## Upstream Coroq

Indica Classic 0.4.0 RC1 is derived from Coroq 1.6.1 (commit `169824f2a324403f9921888d823331c2b6419e31`; canonical
Radicle project https://radicle.network/nodes/iris.radicle.network/rad:z4UZCHMaBaq3yLXwHoG1q5DXVQL5U). Indica 0.3.3
and earlier releases were derived from Coroq 1.5.1 (upstream source tag ebbf1040; canonical Radicle project
https://radicle.network/nodes/iris.radicle.network/rad:z4UZCHMaBaq3yLXwHoG1q5DXVQL5U; upstream forge
https://git.gtahub.st/InternalEXE/coroq). Indica 0.3.0 stable was based on Coroq 1.5.0 (commit
1310262253fb54141a884a5586e1d89a81fd2211). The upstream copyright, GPL-3.0 licence, section 7(e) terms, credits and
third-party notices are preserved in `NOTICE`, `THIRD_PARTY.md`, `CHANGELOG.md` and the older sections of
`launcher/RELEASE_NOTES.md`. Indica never takes updates or packages from upstream Coroq repositories or feeds.

### Upstream Coroq 1.6.1 changes and release process (reference only)

Coroq 1.6.1 (30 December 2026) repairs the 1.6.0 squares over sky and ground when "Dark screen edges" was off and lets
"Heat haze" be turned off again; Coroq 1.6.0 added Flow, HDR look, Color filter, Portable mode, latency in F9, `.asi`
mods, XeSS frame generation up to x4, Lighter DLSS, MFG Unlocker 1.8.1 and the other changes listed in the merged
upstream history in [`CHANGELOG.md`](../CHANGELOG.md). Upstream 1.6.1 keeps the 1.6.0 engine package metadata at
`1.6.0` so its recorded profile still fits and reports `1.6.1` through the release resource; Indica Classic 0.4.0 RC1 does not reuse that upstream profile; its frozen optimized engine and watch come from the internal 0.4.0 Alpha 1 preview. Upstream 1.6.1 also lets a package carry one shader key per graphics-card maker (`cache_digest` and
`cache_digests` in `native/build.json`), with `coroq-engine shader-key --print --by-maker` and
`package_windows.py --shaders-kept/--shaders-measured/--shaders-cache/--title` for keeping players' shaders (see
upstream `docs/releases.md` "Keeping the players' shaders"). The Indica packaging scripts merged that support and its
shader-generation verification, but Indica Classic 0.4.0 RC1 does not claim a kept-shader migration from 0.3.3's 1.5.1 shader keys;
shaders are prepared normally for the new base. Upstream Coroq's own release feeds, downloads branch and asset names
remain reference only: Indica uses only its own signed feeds and assets.

### Upstream Coroq 1.5.1 changes and release process (reference only)

Coroq 1.5.1 brings TrueKeys keyboard/mouse support, the launcher/F10 "FPS first" preset, 16:10 output, extra frame-rate
limit steps (75/90/144), the "Expand all sections" switch, VRAM guidance for cards under 10 GB and engine/launcher
fixes; Indica 0.3.1 and its 0.3.2 hotfix include those changes on top of Indica's identity and QoL work (with Indica's curated six-preset
lineup, including the native 1440p PS5 Pro preset distinct from Ultrawide, replacing the upstream preset list) while keeping the signed Indica
updater described above. Upstream Coroq's own release process is different and is not used by Indica: Coroq publishes
forge release assets (`CoroqSetup.exe`, `Coroq-X.Y.Z-windows-x64.zip`/`Coroq-windows-x64.zip`, small-update zips) plus
a hand-maintained `downloads` branch holding per-version `SHA256SUMS.txt`, `coroq-files.json`, `changelog.json` and
small updates (`Coroq-X.Y.Z-from-A.B.C.zip`), under the forge's permissions; releases can be withdrawn by marking them
pre-release. Indica's updater accepts only its signed `latest.json` feeds and full `indica-payload.zip` assets described
above, and never contacts Coroq's tracks, mirrors or legacy update paths.
