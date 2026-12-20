# Coroq 1.2.7

Channel: stable · 20 December 2026

The game runs with fewer stutters and stops, the picture is cleaner, and the launcher, now named Coroq, keeps your settings, library and saves.

## Changed

### First start
- The launcher is now named Coroq. At first start, your settings, library and saves are copied to the Coroq folders; the former folders stay as a backup until 1.4.
- Shader Preparation runs once more on every graphics card, and the pipeline cache is rebuilt.
- Environment variables now start with `COROQ_`. The former names are still read until 1.4.
- The command line tool is now `coroq-cli.exe`, and its MCP server is named `coroq`: `coroq-cli mcp --install <client>` replaces the former entry.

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
- Queues, old names and formats at the end of their window: none yet. The former folders and variable names are still read until 1.4.

## Known issues
- An installed copy of the former launcher cannot update itself to Coroq. Run CoroqSetup.exe: it upgrades the same installation in place.
- Desktop and Start menu shortcuts made by the former launcher stop working once it is removed. Make them again from the game's menu in the launcher.
- The first start copies your data to the new folders. With many benchmark results, it takes a moment.
