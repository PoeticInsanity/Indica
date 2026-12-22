# Coroq 1.2.9

Channel: stable · 22 December 2026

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
- Import from Kelvaroq: a save you already play in Coroq is left alone, and an interrupted import starts again.
- Discord shows Coroq's name and logo.
- `coroq-cli` commands print in a terminal again.
- What's new shows the release notes, offline too.

---

# Coroq 1.2.8

Channel: stable · 21 December 2026

## New

- AMD Zen 4 processors, such as Ryzen 7000 and 8000, get an engine built for them.
- DLSS 5 (experimental, RTX 50, off by default): NVIDIA's signed library now ships with Coroq.
- Import from Kelvaroq: at first start, settings, library and saves left by Kelvaroq are copied to Coroq.

## Changed

- Frame Warp warps every shown picture, real or generated, and redraws the interface on each one.
- With Frame Warp on, RTX 20 and 30 cards use FSR frame generation.
- Shader Preparation runs once more after the update.

## Fixed

- Artifacts with DLAA, frame generation ×2, Reflex and Frame Warp, most visible in fog and haze.
- Shadows that flickered or jumped in game.

---

# Coroq 1.2.7

Channel: stable · 20 December 2026

First release of Coroq, a fork of Kelvaroq. Changes are listed against Kelvaroq 0.3.1-test.46. The game runs with fewer stutters and stops, and the picture is cleaner.

## Changed

### First start
- The launcher is `Coroq.exe`, the command line tool `coroq-cli.exe`, and its MCP server is named `coroq` (`coroq-cli mcp --install <client>`). Environment variables start with `COROQ_`.
- At first start, settings, library and saves left by Kelvaroq are copied to Coroq's folders. Shader Preparation runs once on every graphics card, and the pipeline cache is built anew.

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
- Saves show progress and play time, and saves left by other emulators can be imported.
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

## Measured
- The benchmark of a build on named hardware: no figures are published for 1.2.7.

## Removed
- Têtes, what only the test builds used: none in this release.

## Known issues
- The first start copies the data left by Kelvaroq. With many benchmark results, it takes a moment.
