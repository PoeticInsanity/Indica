<p align="center">
  <img src="engine/assets/brand/indica-icon.svg" width="128" alt="Indica">
</p>

<p align="center">
  <b>Console compatibility runtime for Windows x64, written in Rust on DirectX 12.</b><br>
  <sub>Indica-branded fork of Indica 1.4.2 (GPL-3.0-or-later), itself a fork of Kelvaroq.</sub>
</p>

<p align="center">
  <img src="docs/assets/brand/badge-version.svg" alt="Version 1.4.2">
  <img src="docs/assets/brand/badge-channel.svg" alt="Channel: stable">
  <img src="docs/assets/brand/badge-license.svg" alt="License: GPL-3.0-or-later">
  <img src="docs/assets/brand/badge-windows.svg" alt="Platform: Windows x64">
  <img src="docs/assets/brand/badge-rust.svg" alt="Rust 1.98.1">
</p>

<p align="center">
  <a href="https://github.com/PoeticInsanity/Indica/releases">Indica releases</a> ·
  <a href="launcher/docs/overview.md">Documentation</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="https://fluxer.gg/ofsm2vQL">Community</a>
</p>

> [!NOTE]
> Indica contains no game. It runs only a game you own, from your own lawful copy of its Xbox Series version.
> Indica never supplies, downloads or changes game files.

**On this page:** [About](#about) · [Highlights](#highlights) · [Requirements](#requirements) · [Install](#install) ·
[Build from source](#build-from-source) · [Repository layout](#repository-layout) · [Documentation](#documentation) ·
[Contributing](#contributing) · [Security](#security) · [License](#license) · [Community](#community)

## About

Indica runs a game made for the Xbox Series consoles on a Windows PC, from the files of a copy you own. The engine loads
the game's x86-64 executable into its own process and runs it natively, unchanged. It implements on Windows the system
libraries the game calls, carries out the console's Direct3D 12 work with the PC's Direct3D 12, and translates the
game's shaders to DXIL.

Indica is a fork of Coroq 1.4.2, which is itself a fork of Kelvaroq. Coroq is Copyright (C) 2026 the Coroq contributors and is distributed under GPL-3.0-or-later.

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
| **Engine** | Runs the game's own x86-64 code natively and implements the console's system libraries on Windows. A Direct3D 12 graphics layer, a shader translator from the console's GFX10 code to DXIL, and crash-safe, content-addressed pipeline caches. Ray tracing, DLSS, FSR and XeSS upscaling, frame generation, NVIDIA Reflex and HDR. Series X and Series S console modes. |
| **Launcher** | A library, then a page per game: its settings, its performance, its saves and its mods. Shaders prepared before play, PC checks (Resizable BAR, memory speed, graphics timeout, storage, conflicting software) and a preset chosen for the graphics card, with its reasons. Saves copied before and after each session. In nine languages. |
| **In game** | **F10** opens the menu: a preset for the whole picture, then graphics, display, controls, sound and the panel, from the keyboard, the mouse or a controller. **F9** shows the frame rate in large figures, the time of the last frames, what holds the frame rate back and the video memory; pressed again, it shows the details. **F12** takes screenshots. |
| **Command line and MCP** | `coroq-cli` runs the launcher's work without its window, with text, JSON, table or CSV output and documented exit codes. `coroq-cli mcp` is a local MCP server on standard input and output: it opens no network listener, and every change asks the player first and keeps a backup. |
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

The full list of changes in this release is in the [changelog](CHANGELOG.md) and the
[release notes](launcher/RELEASE_NOTES.md).

## Requirements

| | Minimum |
| --- | --- |
| **Game** | The Xbox Series version of a game you own, in a folder of this PC. |
| **Windows** | Windows 10 21H2 (build 19044) or later, 64-bit. Windows 11 is recommended. |
| **Processor** | x86-64 with AVX2 (x86-64-v3). 6 cores or more are recommended. |
| **Memory** | 16 GB of RAM is recommended. A game asks for about 34 GB, RAM and paging file together: leave the paging file managed by Windows. |
| **Graphics card** | Direct3D 12 with Shader Model 6.6 and mesh shaders: NVIDIA GeForce RTX 20 series, AMD Radeon RX 6000 series, Intel Arc, or newer. 8 GB of video memory or more is recommended. |

The launcher checks all of this on its first start, then in **Settings › This PC**, and says what is missing.

## Install

Indica is portable: it runs from any folder and needs no installation.

1. Download [`Indica-windows-x64.zip`](https://github.com/EternalEXE/coroq/releases/latest/download/Indica-windows-x64.zip),
   the latest release. The **Releases** page has the installer and earlier versions.
2. Extract the whole archive into a folder of its own, for example `D:\Games\Indica`. Keep the folder complete: the
   engine lives in `native\`, next to `Indica.exe`.
3. Start `Indica.exe`. The programs are not code-signed, so Windows SmartScreen may ask for confirmation
   (**More info › Run anyway**).
4. Add the folder of your game, apply the recommended settings and press **Play**.

Indica keeps its settings, logs and reports in `%APPDATA%\Indica`.

## Build from source

```bash
git clone https://github.com/PoeticInsanity/Indica.git
```

The `downloads` branch holds the archives of the releases, which weigh more than everything else: this leaves it out.

### Tools

- **Windows 10 or 11, x64.**
- **Visual Studio 2022 Build Tools** with *Desktop development with C++*: MSVC v143 and a Windows 10/11 SDK. The SDK
  provides `rc.exe` and `fxc.exe` for the launcher and `dxc.exe` for the engine (set `DXC` to use another `dxc.exe`;
  without one, the engine takes the compiled shaders kept in the tree).
- **rustup.** The engine pins Rust 1.98.1 in [`engine/rust-toolchain.toml`](engine/rust-toolchain.toml); rustup
  installs it on the first build. The launcher builds with stable Rust 1.88 or later.
- **Python 3.11 or later** on `PATH`. The launcher's [`build.rs`](launcher/build.rs) runs
  [`scripts/build_desktop.py`](launcher/scripts/build_desktop.py), which builds the desktop app.
- **.NET Framework 4.8**, part of Windows. The WPF desktop app is compiled by its C# compiler,
  `%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe` (C# 5); no .NET SDK is needed.
- **Git for Windows**, whose Git Bash runs the shell scripts.

### Engine

```powershell
cd engine
cargo build --locked --release -p coroq-engine --bin coroq-engine --bin coroq-watch
```

The programs land in `engine\target\release\`.

Release engines are built with profile-guided optimization: `bash pgo/build.sh`, from `engine\`, builds them with the
profile in [`engine/pgo/coroq.profdata`](engine/pgo) and puts them in `engine\target\x86_64-pc-windows-msvc\release\`.
A profile only fits the code it was recorded on: [`engine/pgo/README.md`](engine/pgo/README.md) explains how to record
it again and which LLVM tools it needs.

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
| [`benchmarks/`](benchmarks) | Anonymised benchmark results shared by testers, one JSON file per release, and their schema. |
| [`docs/assets/brand/`](docs/assets/brand) | The logo, marks and badges used by this page. |
| [`.github/`](.github) | Issue forms and the pull request template. |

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

Every page of `launcher/docs/` also exists in French (`*.fr.md`). The documentation ships with the package, in `docs\`.

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) for the workflow, the commit and code rules, the
checks to run and the release process, and [GOVERNANCE.md](GOVERNANCE.md) for how decisions are made. Everyone taking
part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Security

Do not report vulnerabilities in public issues. [SECURITY.md](SECURITY.md) explains how to report one privately, the
supported versions and the response targets.

## License

Indica is free software, licensed under the **GNU General Public License v3.0 or later**: see [LICENSE](LICENSE).

Indica is derived from Coroq 1.4.2 (Copyright (C) 2026 the Coroq contributors, GPL-3.0-or-later), itself a fork of Kelvaroq. The upstream copyright, licence and trademark notices are preserved in engine/NOTICE, launcher/NOTICE and the THIRD_PARTY.md files.

- Parts of Indica are derived from other free software projects, listed with their authors and licenses in
  [`engine/NOTICE`](engine/NOTICE) and [`launcher/NOTICE`](launcher/NOTICE). Where a part comes from a
  GPL-3.0-only project, builds that contain it are distributed under GPL-3.0.
- Third-party components keep their own licenses: see `THIRD_PARTY.md` and `licenses/` in [`engine/`](engine/THIRD_PARTY.md),
  [`launcher/`](launcher/THIRD_PARTY.md) and [`bin/`](bin/THIRD_PARTY.md).
- [`launcher/research/`](launcher/research) is licensed under GPL-2.0-or-later ([its LICENSE](launcher/research/LICENSE)).
- The BCPack format tables in `engine/crates/coroq-formats/src/bcpack-tables.bin` are not covered by the repository's
  license: see the [asset policy](engine/docs/asset-policy.md#the-one-exception).

**Trademarks.** The GPL-3.0 grants no rights to the Indica name, logo or visual identity (additional terms under
section 7(e), in `NOTICE`). Xbox and Xbox Series are trademarks of the Microsoft group of companies; other names are
trademarks of their owners. Indica is an independent fork, not affiliated with or endorsed by them.

## Community

- **Upstream project:** [Coroq](https://coroq.app) (Copyright (C) 2026 the Coroq contributors, GPL-3.0-or-later)
- **Upstream Fluxer:** [the Coroq server](https://fluxer.gg/ofsm2vQL), for the upstream project's help, setups and discussion.
- **Indica:** an independent Indica-branded fork; Indica is not affiliated with or endorsed by the Coroq project, console makers or game publishers.
