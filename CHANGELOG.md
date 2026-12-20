# Changelog

All notable changes to Coroq are documented in this file.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/), and Coroq follows
[Semantic Versioning](https://semver.org/). The player-facing notes of each release are in
[`launcher/RELEASE_NOTES.md`](launcher/RELEASE_NOTES.md).

## [Unreleased]

Nothing yet.

## [1.2.7] - 2026-12-20

Stable channel. The game runs with fewer stutters and stops, the picture is cleaner, and the launcher, now
named Coroq, keeps your settings, library and saves.

### Added

- An engine built for AMD Zen 5 processors.
- HDR controls, and in the in-game menu HDR highlights, shadow depth and brightness.
- Controls: sprint, walk, aim (hold or toggle), free cursor and first-person keys; scope sensitivity and steady aim;
  mouse steering for each kind of vehicle; stick curves; the DualSense touchpad and the controller battery level; a
  walk speed setting.
- In-game menu (F10): screenshots with F12; performance alerts; first-person view and field of view on foot and in
  vehicles; frame limits in the background and with variable refresh rate; film grain, lens flares, draw distance up
  to 150 % and skipping the intro movies.
- Launcher: PC checks for Resizable BAR, memory speed, graphics timeout, storage and conflicting software; saves with
  progress and play time, and import of saves left by other tools; phone photos, screenshots, past sessions and a
  components page with Repair; desktop and Start menu shortcuts; Play once without mods.
- A video memory gauge for 8 GB graphics cards.
- Error codes: every error starts with a code, such as `gpu.device-lost`, then says how to repair it.
  `coroq-cli explain <code>` says more and `coroq-cli schema` lists the codes.
- A clear message when the processor lacks the instructions the engine needs.

### Changed

- The product is now named Coroq. The command line tool is `coroq-cli.exe` and its MCP server is named `coroq`
  (`coroq-cli mcp --install <client>` replaces the former entry). Environment variables start with `COROQ_`.
- At first start, settings, library and saves are copied to the Coroq folders. Shader Preparation runs once more on
  every graphics card, and the pipeline cache is rebuilt.
- Less processor time per frame, most of all in towns and interiors, and fewer waits between the processor and the
  graphics card.
- Faster translated shaders on every graphics card. Shaders the game needs first are compiled first, and Shader
  Preparation uses several processes.
- On PCs with 24 GB of memory or more, a lighter way to bind textures and buffers and a faster memory allocator.
- Faster loading and streaming: game files go through the Windows file cache and decoded data stays in memory.
  Texture detail is unpacked on the graphics card; logging and audio decoding cost less.
- Resizable BAR is used by default on PCs that have it.
- Picture defaults: DLSS in Quality mode, an output 1440 lines high when no resolution is chosen, and 16× texture
  filtering.
- Ray-traced lighting is calmer and less grainy indoors. Ray Reconstruction stays off by default; when turned on, it
  gets better input and keeps the game's own reflection denoising.
- Frame generation smears less on fast turns and pauses in menus.
- NVIDIA: smaller ray tracing structures. Intel Arc: lighter command lists. 8 GB graphics cards are no longer held to
  1080 lines and use less memory for copies and constants.
- In-game menu: the "Limited by" line is shown by default.
- Launcher: a new layout with a home page, a games rail and tabs. Presets show which one is in use and can be renamed.
  The crash card names the module at fault.
- Log lines read the same everywhere: time, level, subject, then plain words.

### Deprecated

- The former environment variable names and data folders are still read, and kept as a backup, until 1.4.

### Fixed

- A stop at start that happened about once in 22 launches.
- A shader that fails no longer ends the session.
- The game recovers when storage or video memory refuses a request.
- Damaged shader cache entries are rebuilt.
- The short hitch every five seconds while driving.
- Black bars in the sky at dawn and dusk, blocks in sun shadows, squares in fog and indoors, blocky lamp shadows,
  black skin, dark interiors and flickering distant windows.
- Backlit hair no longer glows, and smoke no longer blinks.
- The dim picture at start with HDR.
- Frame generation comes back after Alt+Tab.
- Swapped mouse buttons in Windows are respected.
- AMD: hangs when entering the world on RX 7000 cards, and with seven older shaders on RX 7000 and RX 9000 cards.
  RDNA 4 effects are back.
- Intel Arc: glass and hair are drawn again.

Known issues of this release are listed in the [release notes](launcher/RELEASE_NOTES.md#known-issues).

Earlier releases predate this changelog.
