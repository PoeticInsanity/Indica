# Changelog

All notable changes to Coroq are documented in this file.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/), and Coroq follows
[Semantic Versioning](https://semver.org/). The player-facing notes of each release are in
[`launcher/RELEASE_NOTES.md`](launcher/RELEASE_NOTES.md).

## [Unreleased]

Nothing yet.

## [1.2.9] - 2026-12-22

Even frame generation, and fewer lost graphics devices. Stable channel.

### Changed

- **Upscaling and frame generation:** Generated pictures follow an even cadence, counted from when the graphics card
  made them. `COROQ_FG_CADENCE=0` brings back the former pacing.
- **Upscaling and frame generation:** On RTX 20 and 30 cards, the DLSS frame generation route loads only when it is
  asked for.
- **Engine and performance:** The phase 11 split across recording threads is off by default. `COROQ_P11_SPLIT=1` turns
  it on.
- **Engine and performance:** The frame pacer works only under a frame limit or vsync; no limit is added by default.
- **NVIDIA:** Prebuilt ray tracing structures are no longer compacted on RTX 50 cards, which could lose the device. They
  use more video memory.
- **Shaders:** Shader Preparation runs again once after the update.

### Fixed

- **Upscaling and frame generation:** Judder with frame generation when the graphics card is at its limit, for example
  with DLSS 5: the game's own picture could be shown right after a generated one.
- **Upscaling and frame generation:** Reflex reads its timings again while the engine's own frame generation runs.
- **NVIDIA:** Every present got a new number after a loading screen, until the game was closed. Reflex could not read
  its latency reports and no longer paused while the processor was the limit. Xe Low Latency refused three calls in
  every frame for the same reason.
- **Picture:** Flicker of lighting, cars and textures with frame generation or when video memory is full.
- **Picture:** Draws skipped while the world loads, when no view slot was left for the lists' own views: objects could be
  missing for a moment. There are twice as many of these slots.
- **AMD:** Lost devices with ray tracing on RDNA 2 cards and with a mesh pipeline on RDNA 3 cards. Top-level structures
  are rebuilt in full.
- **Memory and streaming:** Video memory kept by placed textures after their release. Large releases no longer hold up
  the thread that shows the picture.
- **Launcher:** Discord shows Coroq's name and logo.
- **Launcher:** An update checks its files again before it moves any, and each of its steps can be played again: an
  update cut by a shutdown is finished or undone at the next start. The free space is checked before the download, and
  a refused package is downloaded again only from Check now or once the release changes.
- **Launcher:** The version that a first online update replaces is kept, as with later updates, and Settings › Updates
  goes back to it. What's new stays closed after going back, and the automatic check leaves alone the version the
  player came back from: Check now downloads it again.
- **Launcher:** The import from Kelvaroq copies each file and each save aside, then renames it into place. It never
  merges into a save already played in Coroq, copies nothing while Kelvaroq or its game runs, and starts again after
  a cut.
- **Installer:** An update keeps Coroq Setup in the installation, and Setup reads the list of files in any layout.
- **Command line and MCP:** `coroq-cli config`, `list`, `version` and the other launcher commands print in an
  interactive terminal.
- **Launcher:** What's new and `coroq-cli changelog` show the release notes again, offline. The package ships
  `changelog.json` with the notes of every release in every launcher language, and the launcher reads it when the copy
  in its data folder is missing, older or unreadable. When an online update finds a newer release, its
  `downloads/vX.Y.Z/changelog.json` is kept so What's new shows the coming version's notes.

## [1.2.8] - 2026-12-21

Zen 4 engine, Frame Warp on every shown picture, and DLSS 5 in the package. Stable channel.

### Added

- **Engine and performance:** An engine built for AMD Zen 4 processors, such as Ryzen 7000 and 8000. The
  launcher starts it when the processor and Windows support all of its instructions. Zen 5 processors keep their
  own engine, and other processors the standard one. `COROQ_CPU_VARIANT=znver4` chooses it.
- **Upscaling and frame generation:** NVIDIA's signed DLSS 5 neural rendering library 310.9.16 ships in the package,
  checked by size, SHA-256 and NVIDIA's certificate. DLSS 5 stays experimental, off by default and on RTX 50 cards
  only. The Components card lists it.
- **Launcher:** Import from Kelvaroq: once, at first start, the launcher copies the settings, library and saves left
  by Kelvaroq into Coroq's folders, without overwriting a file. Kelvaroq's own folders are left as they are.

- **Launcher:** Automatic updates from the releases of the Coroq repository on `git.gtahub.st`. The launcher checks at
  start, every 10 minutes while it runs, the tray included, and when its window comes back, at most once a minute;
  Settings › Updates has **Check now**. Each check is one GET of the release information. A newer release is
  downloaded in the background from the protected `downloads` branch at the path of its tag, resumed if it was cut,
  and staged only when it matches its SHA-256 in `SHA256SUMS.txt` and its files match its own file list; the launcher
  then offers to restart, and installs once the game is closed. **Check for updates automatically** turns the checks
  off, `COROQ_LAUNCHER_UPDATES=0` turns the feature off entirely, and `COROQ_UPDATE_SOURCE` points the check at
  another forge for tests. A release that cannot be read without logging in is taken as no update, quietly.

### Changed

- **Upscaling and frame generation:** Frame Warp turns every shown picture, real or generated, about the eye without
  reading depth, and recomposes the interface on each one. Frame generation starts from the picture without the HUD,
  and stick pitch is filtered by default. `COROQ_FRAME_WARP_BACKEND=ngx` uses NVIDIA's warp instead.
- **Upscaling and frame generation:** With Frame Warp on at start, the DLSS frame generation route of RTX 20 and 30
  cards and XeSS frame generation are not loaded. Those cards use FSR frame generation with Frame Warp.
- **Setup:** Coroq Setup has its own application id and leaves other installations alone. Environment variables use
  the `COROQ_` prefix only.
- **Shaders:** The shader and pipeline caches are built anew once, and Shader Preparation runs again.

### Removed

- **Launcher:** `coroq_pq.dll` is no longer part of the package.

### Fixed

- **Upscaling and frame generation:** Artifacts with DLAA, frame generation ×2, Reflex and Frame Warp, most visible in
  fog and haze.
- **Engine and performance:** Shadows that flickered or jumped while the lighting phase ran on several threads. The
  split now keeps the game's order, and it is off by default for now: `COROQ_LIGHTING_SPLIT=1` turns it on.

## [1.2.7] - 2026-12-21

First release of Coroq, a fork of Kelvaroq. Changes are listed against Kelvaroq 0.3.1-test.46. Stable channel.

### Added

- **Engine and performance:** An engine built for AMD Zen 5 processors. The launcher starts it when the processor and
  Windows support all of its instructions, and the standard engine otherwise.
- **Engine and performance:** Native AVX2 versions of four of the game's busiest functions. Each one is used only once
  the game's code is checked to match.
- **Picture:** HDR highlights, shadow depth and brightness, in F10 and the launcher. Left alone, the game keeps its own
  values.
- **Picture:** A Dolby Vision setting. On Auto, the HDR10 metadata is left out while Windows sends Dolby Vision. An
  experimental hold keeps Windows composing the screen.
- **Picture:** First-person view, on foot and while driving, with its own key and field of view.
- **Picture:** Tree distance, up to 400 %: trees and bushes keep their full detail farther away.
- **Picture:** Free-roam rain, off by default. Rain falls again outside missions when the weather is wet, and
  thunderstorms rain instead of staying dry. Missions and cutscenes keep their own weather.
- **Ray tracing:** With Ray Reconstruction on, a setting chooses which shadows it cleans: the game's own denoising, the
  sun's shadows, or the sun's and the lamps'.
- **Upscaling and frame generation:** DLSS 5, experimental and off by default, on RTX 50 cards with NVIDIA's signed file
  and driver 610.88 or later. It reworks the finished picture before frame generation, with any upscaler. Settings set
  its strength, local detail, local tone, faces, working size, model preset, style and automatic mask. It steps aside
  while video memory runs short, and a session that ended while it ran starts the next one without it.
- **Upscaling and frame generation:** FSR version (Auto, FSR 4 or FSR 3.1) and FSR sharpening (its own RCAS, or NIS)
  settings. F10 names the FSR version that will run.
- **Upscaling and frame generation:** DLSS frame generation turns itself off for the rest of the session after two long
  graphics card waits within a minute, instead of stalling the game.
- **NVIDIA:** Two 5090 UltraHQ profiles for a desktop RTX 5090: native 4K with DLAA, or 4K with DLSS Quality, every
  setting at its highest. They show only on that card.
- **Memory and streaming:** A Resizable BAR setting in the launcher. Off stops every use the engine makes of it. On
  NVIDIA cards, it also sets Resizable BAR in the driver profile.
- **Memory and streaming:** A notice when the Windows page file is off or very small, with the advice to let the system
  manage it.
- **Game (saves):** Timed copies of the saves folder, every 15 minutes when the game has saved since the last copy. The
  8 newest are kept.
- **Game (controls):** Sprint, walk, steady aim, mouse sensitivity up and down, free cursor and first-person keys. Aim
  on hold or toggle. Scope, vertical, vehicle and stick sensitivity, and stick curves.
- **Game (controls):** Mouse steering and flying for each kind of vehicle, with bike lean, aircraft roll or yaw, and
  inverted pitch. Steering keys turn gradually or at once, and each kind of vehicle has its own camera return.
- **Game (controls):** DualSense touchpad swipes press the D-pad, and a split click opens Menu or View. The launcher
  shows each controller's type, connection and battery level.
- **Game (controls):** Controller lights: the Xbox button and the PlayStation light bar follow the game's colors and
  glow with strong rumble, and the DualSense player light stays on. Each one is a setting.
- **Game (controls):** Keys, mouse and controller settings can be saved to a file and loaded back, in F10 and the
  launcher.
- **Game:** Screenshots with F12. They and the game's own captures are saved as PNG files in Pictures\Coroq, and HDR
  pictures are tone mapped.
- **In-game menu:** 31 new settings across F10 and the launcher. Picture: film grain, lens flares, field of view on foot
  and in vehicles, and draw distance up to 200 %. Ray tracing: denoiser tuning, Ultra global illumination, experimental
  upgrades for the High tier, Ultra GI probe spacing, hair in sun shadows, and the Ray Reconstruction model and
  reflection denoisers. DLSS 5: strength, local detail, local tone and faces. Controls: walk speed, camera turn speed
  and a first-person key. Sound: audio cores and real-time audio. Engine: skip intro movies, weather fix, rendering
  threads, asynchronous compute queue, Windows file cache, frame queue limit, HDR start refresh, large streaming pool,
  motion repair, and keeping the DLSS upscaler loaded under Ray Reconstruction.
- **In-game menu:** Performance alerts in three modes (Auto, Always, Off). A short note names the setting to change when
  video memory, PC memory or shaders run short. F11 dismisses it, or shows and hides the limit line.
- **In-game menu:** Frame limits in the background (30 or 60 FPS) and for variable refresh rate, just under the screen's
  refresh rate.
- **Launcher:** Troubleshooting rows for the engine's own fixes and switches, each with a short help: render size on a
  16-pixel grid, frame generation pause in game menus, ray tracing hold after loading, compact prebuilt structures,
  indirect draw guard, breakable glass prepass and Wave32 compute on AMD, distant window lights fix, zlib decoder and
  decoded data cache, driver shader cache trim, shared memory pressure, room for world entry, copy heap size, five
  barrier switches, steady water ripples, motion blur with frame generation, background saving, audio decoder rest,
  mouse back after overlays, right click free in vehicles, rain in thunderstorms, distance steps back for streaming, and
  extra streaming memory. A row set by an environment variable says so.
- **Launcher:** A Mods tab in the game's details replaces the Mods page. A switch gives a game its own list instead of
  the common one.
- **Launcher:** PC checks for Resizable BAR, with BIOS steps for each motherboard maker; memory speed; the graphics
  timeout; the game and cache drives; controller remappers; overlays; processor instructions; the Visual C++ runtime;
  Game Mode; power; the display's refresh rate; GPU scheduling; game files and the game version. Memory integrity gets a
  neutral note, not a warning.
- **Launcher:** Saves show progress and play time. Snapshots can be pinned, new saves can be copied to a folder of your
  choice after each session (the 10 newest copies kept), and you can import saves left by other tools, with a backup
  first.
- **Launcher:** Phone photos with PNG export, the latest screenshots on the Saves tab, the last 30 sessions on the Tools
  tab, and a Components card with the version and check state of each upscaler and frame generation library, and Repair.
- **Launcher:** "Fits in video memory": an estimate from the engine and from your last session's peak, with Reduce to
  fit and Undo. Heavy VRAM and Experimental badges on settings rows.
- **Launcher:** Find games looks in XboxGames, Games and the Steam libraries. Desktop and Start menu shortcuts. Play
  once without mods, and Relaunch without mods after a crash with mods loaded.
- **Launcher:** Reduce transparency: solid panels instead of glass, in the launcher and in F9 and F10. It also follows
  Windows' transparency and high contrast settings.
- **Launcher:** Settings > AI agents: what agents may do, family by family; reads with or without asking; the time to
  answer; Install, Remove or Copy for each AI client.
- **Launcher:** A notice before Shader Preparation when free memory is low. `--minimized` and `--tray` start options,
  and a second start brings the open window back.
- **Command line and MCP:** New `coroq-cli` commands: `live`, `stop-game`, `settings set` and `reset`,
  `recommend [--apply]`, `vram`, `doctor`, `crash`, `logs`, `saves`, `mods`, `shaders`, `controls export` and `import`,
  `version` and `open`. Output as `--format json|table|csv`, or `--quiet`. Each change asks first, as in the launcher,
  and keeps a backup.
- **Command line and MCP:** `coroq-cli help <command>`, shell completion for PowerShell, bash and zsh, and
  `coroq-cli mcp --install`, `--uninstall` and `--clients` for eight AI clients, with `--print-config` for others.
- **Command line and MCP:** The MCP server offers 24 more tools: live figures, the game, settings, advice, video memory,
  PC checks, crashes, logs, saves, mods, shaders, keys, version and release notes. It speaks protocol 2025-11-25, with
  output schemas and progress for jobs.
- **Command line and MCP:** Error codes: every error starts with a code, such as `gpu.device-lost`, then says how to
  repair it. `coroq-cli explain <code>` says more, `coroq-cli schema` lists the codes, and `--color auto|always|never`
  and `NO_COLOR` set the colors.
- **Benchmark:** Results carry a failure code and the hook's checksum, and are flagged when other programs used more
  than 15 % of the processor. A route that falls behind reads as slow streaming, not a crash, and
  `coroq-cli bench --json` adds the failure code.
- **Diagnostics:** A log line for each frame-time spike says what the engine did meanwhile. Each minute, lines on frame
  pacing and on the driver's own shader compiles and cache size.
- **Diagnostics:** Each change of render size is logged with its cause, with a matching row in the F9 advanced panel.
  The video memory estimate is logged once the world is drawn and added to the report, with the driver version of every
  graphics adapter and the graphics timeout settings.
- **Diagnostics:** The report has a text preview to check and edit before copying, with stronger masking. The crash card
  names the faulting module and its likely cause.
- **Diagnostics:** A clear message, listing every missing instruction set, when the processor lacks what the engine
  needs.

### Changed

- **Coroq:** The launcher is `Coroq.exe`, the command line tool `coroq-cli.exe`, and its MCP server is named `coroq`
  (`coroq-cli mcp --install <client>`). Environment variables start with `COROQ_`.
- **Import:** At first start, settings, library and saves left by Kelvaroq are copied to Coroq's folders. Shader
  Preparation runs once on every graphics card, and the pipeline cache is built anew.
- **Engine and performance:** Less processor time per frame, most of all in towns and interiors, and fewer waits between
  the processor and the graphics card. Game barriers are merged and batched, buffer views and textures are made ahead on
  worker threads, lookups take fewer locks, and logging runs on its own thread.
- **Engine and performance:** The lighting phase, the longest part of the frame in dense scenes, is split across two to
  four recording threads, and another render phase across two.
- **Engine and performance:** The graphics driver's background threads are left free by default, instead of held on two
  idle processors. The first session after a driver or engine update has far fewer long frames.
  `COROQ_DRIVER_BG_THREADS=low` brings back the old placement.
- **Engine and performance:** Thread priorities follow the frame: the game's frame thread and recording threads run
  above its job workers, and pipeline workers take the priority of the thread waiting for them. Game threads flush
  denormal numbers to zero, as the console does.
- **Engine and performance:** On Ryzen processors with two CCDs, the game runs on one, the V-Cache one on X3D models,
  and background work on the other. The CCD placement setting can also move Coroq's frame threads there, or turn this
  off. The processor cores setting gains Auto and No LP-E cores.
- **Engine and performance:** On PCs with 24 GB of memory or more, a lighter way to bind textures and buffers. Above 24
  GB, a faster memory allocator.
- **Engine and performance:** Frame rate limits are paced on fixed deadlines. With vsync and a limit at a whole fraction
  of the refresh rate, the matching sync interval is used.
- **Picture:** Defaults: DLSS in Quality mode; with no resolution chosen, the output follows the screen's height, at
  most 1440 lines; under Auto texture filtering, 16× where the game asks for anisotropic filtering.
- **Picture:** The intro movies are skipped by default, and the game starts at its loading screen.
- **Picture:** Game settings whose higher values break the picture are held: ray-traced sun shadows at Low; ray-traced
  local shadows, trees and thin-surface light at the game's own value; tree tessellation off.
- **Picture:** The HDR interface white goes from 80 to 500 nits, and it changes while the game runs.
- **Ray tracing:** Ray-traced lighting is calmer and less grainy indoors. Global illumination is held at High by
  default, because Ultra turns outdoor fog white, and the denoiser tuning is the game's own. Settings lift both.
- **Ray tracing:** Ray Reconstruction stays off by default. When turned on, it gets cleaner input: one mask for reactive
  and transparent surfaces, guides built off the game's thread, and reflection hit distances. It keeps the game's
  reflection denoising, and uses model E in the quality modes and F in the performance modes.
- **Ray tracing:** Ray tracing structures cost less to build, and reflections follow the global illumination tier for
  full or half resolution. On AMD cards, ray tracing waits about a second after a loading screen.
- **Upscaling and frame generation:** One rule decides the render size: the upscaler's mode or your scale, or with the
  upscaler off, the game's own size at your scale. Render scale now works with the upscaler off. The launcher and F10
  show the real render size, and scaled sizes sit on a 16-pixel grid.
- **Upscaling and frame generation:** DLSS uses DLAA from 98 % of the output. With no preset chosen, the model is K up
  to Balanced, M in Performance and L in Ultra Performance; RTX 20 and 30 cards keep K. Super Resolution no longer takes
  the game's reactive mask, so lights, glass and particles are steadier.
- **Upscaling and frame generation:** Frame generation smears less on fast turns: the motion of camera turns is
  repaired, and the game's camera turn limit is lifted. It pauses in game menus and while F10 is open. Motion blur is
  divided by the frame generation multiplier, and generated frames are paced more steadily.
- **Upscaling and frame generation:** Only the swap chain goes through Streamline, so frames cost less with frame
  generation off. XeSS frame generation starts on every brand of graphics card.
- **NVIDIA:** Shader Preparation fills the driver's own shader cache for the engine program the game runs, and waits for
  the driver's background compiles to finish, so the driver no longer compiles heavy pipelines again in play.
- **NVIDIA:** Smaller ray tracing structures. The driver profile gives every card a 2 GB shader heap.
- **NVIDIA:** Reflex: Off is fully off, its markers frame the real present, and its sleep pauses while the processor
  limits the frame rate.
- **NVIDIA:** RTX 20 and 30: the DLSS frame generation route stays unloaded when XeSS frame generation is chosen, and
  F10 says why.
- **AMD:** Compute shaders run in 32-lane waves where they allow it. A setting turns this off.
- **Intel:** Arc Alchemist gets lighter command lists. On Arc cards, Auto picks XeSS before FSR.
- **Memory and streaming:** Faster loading and streaming: game files go through the Windows file cache, decoded data
  stays in memory, and a faster zlib decoder is the default. Texture detail is unpacked on the graphics card, and
  logging and audio decoding cost less.
- **Memory and streaming:** Resizable BAR is used by default on PCs that have it. The engine writes graphics memory in
  place and keeps its tables in card memory, and its upload memory too on cards of 12 GB and more.
- **Memory and streaming:** Cards with 14 GB or more, in PCs with 24 GB of memory or more, may stream up to 12 GB of
  textures. When the game's streaming memory is full, it may borrow up to 2 GB more, and extra draw distance steps back
  until there is room.
- **Memory and streaming:** On PCs with 24 GB of memory or less, idle copies of graphics memory are released after a few
  seconds. Streamed memory is committed ahead on a background thread.
- **Memory and streaming:** 8 GB graphics cards are no longer held to 1080 lines, and use less memory for copies and
  constants. Cards under 10 GB reserve their video memory budget with Windows.
- **Shaders:** Faster translated shaders on every graphics card. Costly lighting and material work is skipped where no
  pixel needs it. Shaders the game needs first are compiled first, and Shader Preparation uses several processes.
- **Shaders:** Shader and pipeline caches are crash-safe pack files, and every entry is sealed: a damaged, cut or
  foreign entry is translated again.
- **Shaders:** Fewer pipeline hitches in play. Pipelines drawn in earlier sessions stay loaded while the card has room,
  pipelines made while the world loads are kept, and the fade-in variants of drawn pipelines are made ahead.
- **Game (saves):** Saves are written off the game's thread by default, and every way the game can end waits up to 5 s
  for them.
- **Game (controls):** The mouse picks one of the 8 weapon wheel slots, and the slot stays chosen on release. The
  vehicle camera's Auto return waits for the mouse to rest 3 s.
- **Game (audio):** Audio decoders run on the fast cores and wait on the sound already buffered. Opus audio decodes
  faster.
- **In-game menu:** The "Limited by" line is shown by default, and it names Shader Preparation when that holds the frame
  rate back.
- **In-game menu:** F9, F10 and notices are redesigned in blurred glass, with the launcher's palette, fonts and flat
  logo, in its light or dark theme. Rows show badges such as Next launch, Set by an environment variable, and
  Unavailable.
- **Launcher:** A new look: blurred glass in light and dark themes, new fonts, a flat logo, one icon set, and an amber
  Play button that stays readable on any cover. The window has its own frame with Snap Layouts, and glass dialogs
  replace the Windows message boxes in the launcher and Setup.
- **Launcher:** A new layout. The rail lists your games with their preparation state, then Add games, Warm-up, What's
  new, Help, Report an issue and Settings. The home page shows the featured game, the last session, shaders, saves and
  screenshots. Each game has a banner and Overview, Game settings, Saves, Mods and Tools tabs.
- **Launcher:** Settings has a side list (General, Storage, Updates, Hardware, Diagnostics, AI agents, About) and a
  search. Long lists show six rows and Show all, every page keeps its scroll position, and wheel scrolling is smooth.
- **Launcher:** Quieter pages: one status line under each game's title, the channel only in About, and fewer badges and
  icons. The stop card leads with Relaunch.
- **Launcher:** An animated mark on loading screens: the game's launch window, Shader Preparation, the launcher's
  loading states and Setup's progress. It stays still when Windows animations are off.
- **Launcher:** Presets show which one is in use and can be renamed. They keep this PC's monitor, audio device, HDR
  calibration, refresh rate and gamma, and Restore previous settings undoes a load. The PS5 Pro preset raises shadows
  and reflections, and the RTX 5090 profiles use high see-through shadows.
- **Launcher:** The game window's title bar follows the launcher's theme, and borderless full screen has square corners.
  The About page links to the community server.
- **Launcher:** System libraries load from System32 only, so a stray library beside the launcher is ignored.
- **Setup:** Coroq Setup and the installer are restyled in both themes. Texts say what is installed and that no game is
  included, with "Step N of 4" and Install, Update or Reinstall titles. The Journal and first-run setup use the
  launcher's look.
- **Command line and MCP:** AI agents and the MCP server are allowed by default, for new installs and for those that
  never chose. A player who turned them off stays off, each change still asks first, and `COROQ_MCP=0` closes
  everything.
- **Command line and MCP:** Channels accept both names: `stable`, `beta`,
  `testers`. `--version` prints the version and the channel.
- **Benchmark:** The built-in benchmark runs as one module inside the game, and every run starts a new game: there is no
  save to choose. Routes: the main route, and an Atlantic road at night or by day and night; the five-zone route stays
  as a fallback. Expert options sit behind Advanced.
- **Diagnostics:** Log lines read the same everywhere: time, level, subject, then plain words. Engine messages say what
  is missing, then the fix.

### Removed

- **AMD:** The AMD frame rate fix batch file. The setting it changed is already off by default on every card.
- **Benchmark:** The separate script-hook bundle, its scenarios and the bundled save. The benchmark is built in.

### Fixed

- **Engine and performance:** A stop at start that happened about once in 22 launches.
- **Engine and performance:** Crashes and stops after about 10 minutes of busy play, when a game job is destroyed while
  queued, at the game's texture release check, when a worker pool runs empty, when the draw or tree record pool fills
  up, in the game's model check, on very large shaders, and when an older Visual C++ runtime loads first.
- **Engine and performance:** Page faults and lost devices: what the game retires while its command lists are still open
  now waits for those lists, abandoned lists are given up sooner, and freed view slots come back only once their lists
  finish.
- **Engine and performance:** The game recovers when storage or video memory refuses a request: command lists, heaps and
  texture memory are retried instead of ending the session.
- **Engine and performance:** The short hitch every five seconds while driving. Play no longer freezes for seconds when
  streamed memory is full, large batches of released objects no longer stall the present, and presenting generated
  frames no longer holds up the graphics queue.
- **Engine and performance:** Display driver faults on 8 and 10 GB cards when new pipelines were first bound from
  several threads at once.
- **Engine and performance:** A white screen with trainers. On hybrid laptops, the game no longer loses its swap chain
  at the first present.
- **Picture:** Black bars in the sky at dawn and dusk, blocks in sun shadows, squares in fog and indoors, blocks in
  light shafts, dark 8×8 tiles, coarse lighting squares, blocky lamp shadows, black skin, dark interiors and flickering
  distant windows.
- **Picture:** Backlit hair no longer glows, and smoke no longer blinks. Hair and beards no longer flash grey, fading
  characters no longer flash opaque, and skinned clothes no longer stretch.
- **Picture:** The dim picture at start with HDR. With HDR off, the game gets a proper SDR range.
- **Picture:** Car paint, roads and highlights no longer shimmer under an upscaler: the console's secondary texture bias
  is no longer passed. `COROQ_SECOND_LOD_BIAS=1` brings it back.
- **Picture:** Water: squares, stale color and red fringes at its edges, lost local light, and foam and ripples that
  dropped out or doubled.
- **Picture:** The dark speckled trail beside the player while turning, black blocks in fog at the edges of near
  objects, and bright patches and flickering points at Ultra global illumination.
- **Picture:** Missing shadow casters, lost draws and colored squares after about 10 minutes on 8 GB cards, stray
  geometry from unfilled indirect draws, and objects culled at the screen edge.
- **Picture:** Fire losing pixels and drawing long triangles on burning trees, fire and smoke volumes cut short, and
  corrupted facial animation.
- **Picture:** Black and miscolored surfaces with ray tracing off. No NaN or infinite value reaches the screen any more.
- **Picture:** Smeared cutscenes and black phone photos. Small text and thin lines no longer alias when the interface is
  larger than the window.
- **Picture:** Missing or stale textures after a streamed address is reused, from incomplete streamed reads, and in
  views over another format. One-tap point filtering is sharp again, and shadow filtering keeps the game's own.
- **Ray tracing:** Reflections: mixed reflections at 4K native and with DLAA, a dot grid on cars and metal at Ultra,
  dark lines every 8 pixels on paint, glass and water, water without reflections, NaN reflections, and black or stale
  tiles at native 4K.
- **Ray tracing:** Shadows and lighting: tinted tiles, dark blocks in foliage sun shadows, triangles missing from
  shadows and reflections, and the lower part of the picture losing global illumination with fine probes at large render
  sizes.
- **Ray tracing:** A crash on geometry without index data, and reads of freed structures after a rebuild.
- **Ray tracing:** With Ray Reconstruction on: ghost copies in the sky, flickering or perforated car windows, rain and
  particles, and grainy reflections.
- **Upscaling and frame generation:** A black band at the bottom or right edge with dynamic resolution. DLSS ignores bad
  input values, and its jitter cycle is long enough.
- **Upscaling and frame generation:** Frame generation comes back after Alt+Tab and after a stall. It no longer ghosts
  after a resolution or upscaler change, flickers for one frame or uses stale input. The HUD and subtitles no longer
  smear or flicker in generated frames, since the interface is passed apart.
- **Upscaling and frame generation:** Crashes in Streamline when NVIDIA's model cache cannot be read, and in FidelityFX
  after a device removal. FSR frame generation no longer keeps a processor core busy.
- **Upscaling and frame generation:** The first sharpened frame no longer hitches, CAS sharpening keeps HDR highlights,
  and an upscaler mode change no longer halves the texture pool.
- **Upscaling and frame generation:** Frame Warp's edge passes are built again, and Frame Warp works without the
  launcher.
- **NVIDIA:** Ray Reconstruction falls back to model E on drivers older than 580.00. At ×3 and ×4 frame generation on
  RTX 20 and 30, the Reflex sleep stays on, which avoids driver faults. NVAPI loads only from System32, and only on an
  NVIDIA adapter.
- **NVIDIA:** Bright areas and misplaced light cells in lighting and global illumination. With Ray Reconstruction on a
  card with little memory, Super Resolution is no longer made again right after it was let go.
- **AMD:** Hangs when entering the world on RX 7000 cards, and with seven older shaders on RX 7000 and RX 9000 cards.
  RDNA 4 effects are back.
- **AMD:** A crash at the first FSR frame on RX 6000 and RX 7000 cards: FSR 3.1 is now the default on every card but the
  Radeon RX 9000 series, which keeps FSR 4.
- **AMD:** A compiler crash or device loss at world entry on RX 9070 XT, 9060 XT and 7900 XT, and a device removal
  seconds later on RX 7000 and RX 9000.
- **AMD:** RX 6000 device faults in the world and with buffers past 4 GB. An RX 7600 hang on the first ray-traced
  frames, a hang at start from the breakable glass prepass outside RDNA 3, and an RDNA 4 driver hang in ray tracing.
- **AMD:** Lost sunlight on RX 7800 XT, black 16×16 blocks in sunlight, also on Intel, and a blown-out picture with FSR
  on some cards. Anti-Lag 2 no longer drops the frame rate when its driver wait hangs. The RX 7600M XT is treated as
  RDNA 3.
- **Intel:** Arc: glass and hair are drawn again, without green or magenta glass. No more random lit or dark 8×8 shadow
  tiles, Arc Alchemist's sun shadows keep their casters, and large shaders no longer stall the driver's compiler for
  minutes. Ray tracing shaders no longer hang.
- **Memory and streaming:** Stalls of up to half a second during streaming bursts, and of tens of milliseconds when
  reading large textures.
- **Memory and streaming:** 8 GB cards no longer crush textures after a brief dip. The map screen no longer loads
  forever on tight budgets, and video memory no longer keeps growing on long drives.
- **Memory and streaming:** Missing textures under low video memory, and a texture allocator failure that left streamed
  textures without memory. Storage reads refused near the memory limit are split and retried.
- **Memory and streaming:** A story cutscene that stopped the game when its streaming memory ran out. Other programs
  trimming their memory no longer trigger the pressure guard.
- **Shaders:** A shader that fails no longer ends the session. Damaged shader cache entries are rebuilt.
- **Shaders:** Pipelines the driver refuses twice are set aside instead of failing every Shader Preparation, and some
  pipelines are no longer prepared again at every start. Cards without double precision in shaders no longer refuse
  pipelines.
- **Shaders:** Under memory pressure, draws wait for their pipeline instead of being skipped, so objects no longer go
  missing.
- **Shaders:** GPU hangs and device removals: blinking particle emitters and hangs on 32-lane cards, a lane leaving
  before a group barrier, and fire lists that never ended.
- **Game (saves):** A damaged newest save no longer loses your saves: the last good version loads, and the damaged one
  is set aside.
- **Game (saves):** Saving checks free space first, and retries when an antivirus or cloud sync holds the file.
- **Game:** The weather no longer stays stuck when a script leaves it, and missions and presets keep their own.
- **Game:** The game starts without MicrosoftGame.config, with a warning. Mods load their libraries from their own
  folder first, and a faulty mod no longer drops the frame rate.
- **Game:** Photo mode returns its saved picture, HDR screenshots roll highlights off instead of clipping, and phone
  pictures are no longer skewed on screens that are not 16:9.
- **Game (audio):** On 5.1 outputs with back speakers, the side channels play on the back speakers. XMA decoding errors.
- **Game (controls):** Swapped mouse buttons in Windows are respected. The right mouse button no longer opens the weapon
  wheel in vehicles; Tab still does.
- **Game (controls):** The mouse comes back after an overlay such as Alt+Z takes it. A stick takes the map cursor back
  from the mouse, a key press takes map navigation back, and the map cursor stays on the map on 16:10 and taller
  screens. Short key presses survive hitches.
- **In-game menu:** The overlay no longer shows the upscaler as Off at times.
- **Launcher:** Play time counts on a steady clock, so sleep and clock changes no longer add to it. Settings changes are
  no longer lost when an antivirus holds the file.
- **Launcher:** Grey Windows caption buttons over the title bar, unreadable key caps in the light theme, and a literal
  "\n" in Polish and Chinese texts.
- **Setup:** A canceled setup no longer leaves files behind, and the language list has its panel again.
- **Diagnostics:** The device-removed report no longer blocks, and heap corruption is written to crashes.log. The
  Journal no longer cuts source names, and the crash card names the session's own error.

Known issues of this release are listed in the [release notes](launcher/RELEASE_NOTES.md#known-issues).
