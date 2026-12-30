# Benchmark and results

`Docs / Benchmark and results`

Everything the launcher measures is on the **Performance** tab of a game's page: the figures of a running game, the benchmark and its runs, two runs side by side, and the past sessions.

**On this page:** [Performance at a glance](#performance-at-a-glance) · [Live](#live) · [The benchmark](#the-benchmark) · [Start a run](#start-a-run) · [During the run](#during-the-run) · [Runs](#runs) · [A run](#a-run) · [Frame pacing](#frame-pacing) · [Compare two runs](#compare-two-runs) · [Compare settings](#compare-settings) · [Screenshots](#screenshots) · [Sessions](#sessions) · [Your results stay on this PC](#your-results-stay-on-this-pc) · [When a run stops](#when-a-run-stops)

## Performance at a glance

At the top of the **Performance** tab, **Performance at a glance** summarizes the current choices before any run:

- **Frame generation** — on or off, with its generator and multiplier.
- **Active route** — how generated frames reach the display (for example direct NGX, FSR, XeSS or off); an unofficial route is named as such.
- **Video memory** — the budget and card total the panel can work out, with the estimate for the current settings.
- **Last observed** — the highest video memory use seen in the last session, when one has been recorded; otherwise it says nothing has been observed yet.

The hint under it says the panel comes from the current settings and the last session's capabilities, and changes when the card or settings change. Where the card is unknown or a figure is unavailable, the panel says so instead of showing a value. The panel stays at the top of every Performance view.

## Live

**Live** comes first while the game runs, and only then. It shows the figures of the in-game panel in the launcher's window, for a second screen: the frame rate, the latency, a graph of the frame times over the last minute or the last ten, and what the processor, the graphics card and their memory are doing. What limits FPS is in orange. The 1% and 0.1% lows cover the last thousand frames, ten seconds at least.

The in-game panel does not need to be shown. The game sends the figures only while this view is on the screen: nothing is computed when the tab is hidden or the window minimized. During a benchmark, the card of the run replaces it. A game started before an update of Indica may not send its figures: the view then says so, and F9 shows them in the game.

## The benchmark

Made by enzo_frnt and its team (GPL-3.0 license), adapted for Indica. A scripted camera flies six zones, at noon then at 22:00, the same on every PC: Island road, Downtown, Coast, Port road, House and Fast drive. Each run starts a new game straight into the open world: no save is used, and yours are never read. At the end the game closes by itself and the run opens on the tab.

Prepare the game's shaders first. A run started before they are ready counts the stutters of the shaders compiled during the run: the launcher says so, offers to prepare them and then start by itself, and marks a run started anyway. A marked run is never compared with those whose shaders were ready.

## Start a run

**Run the benchmark**, on the **Performance** tab, opens the choices.

| Setting | Choices | What it does |
| --- | --- | --- |
| **Settings** | **Yours**, **GPU test**, **CPU test** | the game's settings during the run, below |
| **Runs** | 1, 2, 3, 4, 5, 10 | the route flown that many times in the same game; the series gives the average and the spread |
| **Warm-up lap** | off by default | one lap before the measured ones: steadier results. Without it, two runs can differ by up to 3 % |
| **No panel** | on or off | nothing is shown over the game during the run; the progress stays in the launcher |
| **Note** | free text, 500 characters | an overclock, an undervolt, what ran beside the game |

The duration comes from this PC's earlier runs once there are some. A line warns when other programs use more than 15 % of the processor: close them first.

| Settings | What the run uses |
| --- | --- |
| **Yours** | the game's settings as you set them |
| **GPU test** | native 4K, rendered and shown at 3840 × 2160, ray tracing where the card has it, no upscaler, no frame rate limit |
| **CPU test** | 1280 × 720, the upscaler in Performance (DLSS on an RTX card, FSR otherwise), ray tracing off, no frame rate limit |

**GPU test** and **CPU test** run in Series X, without frame generation, extra rendered frames or Ray Reconstruction, with Reflex off, from settings of their own: yours are back for the next game. What is not named here is at Indica's defaults, whatever you chose; only the language, the sound and the screen stay yours. Three things still depend on the card: ray tracing, the upscaler of the CPU test, and the streaming memory, which the launcher picks for the card. When the game is set to Series S, its Series X shaders have to be ready too: the launcher says so before the run.

## During the run

> [!WARNING]
> Do not open a menu or switch windows: a faded screen stops the run.

- **Runs** shows the run at its top: the zones done and the one in progress, the frames rendered now and those over 100 ms. The green button above says how long is left. The game shows its progress too, unless **No panel** is on.
- When the game waits for something the benchmark cannot do, an amber line says what, with **Switch to the game**.
- Your mods and script hooks are disabled during the run and back for the next game. Programs that inject themselves on their own (a trainer, an overlay, a ScriptHook started apart) stay: close them before. See [Mods](mods.md).
- **Stop the game** ends the run. In a series, finished runs are kept and the one in progress is dropped.

## Runs

**Runs** lists the runs of this PC, the newest first, with a graph of the runs that share the newest one's settings.

- Runs of one day with the same settings, version, card and driver are grouped, with their average and spread. An amber sign marks a group whose runs differ too much for the average to be reliable.
- A series, a comparison of settings and the sweeps of the [command line](cli.md) and of AI agents are groups too. Click a group's title to open it.
- Tick two runs, then **Compare the two**.
- Interrupted runs stay hidden until **Show interrupted**.
- The menu beside **Run the benchmark** exports every run (CSV) and opens their folder.

## A run

| Figure | Meaning |
| --- | --- |
| **Rendered** | the frames rendered a second: the game's own and those of [Indica Flow](f10-graphics.md) |
| **Displayed** | with frame generation, the frames shown a second |
| **Frame pacing** | with frame generation or Indica Flow, how evenly the frames came, [below](#frame-pacing) |
| **1% low**, **0.1% low** | the frame rate of the slowest rendered frames, those of Indica Flow included |
| **Frames over 100 ms** | the stutters you see, with the longest |

Indica Flow has the graphics card draw the game's scene once more, half a step further; it does not make up a frame from two others, as frame generation does. The game itself keeps its own pace: 80 FPS with 40 by Indica Flow is a game that runs at 40. **Indica Flow in F9**, among the settings of the [panel](f10-overlay.md), shows its part here too: under the figure, in the list, in Compare and in the copied summary. The export and the result files always give it.

Under **Rendered**, the change from the previous run with the same settings, version, card and driver, or "same as the last run" when it is smaller than the difference between two identical runs (1 % after a warm-up lap, 3 % without it).

**Frame times** shows every zone, with its frame rate and what limited it: the graphics card, the processor, VRAM, RAM or the frame rate limit. Point at the graph to read it. **Settings** and **Conditions** say what the run was measured with: route, version, driver, GPU clock, VRAM peak, other programs, power plan. The clock is read on NVIDIA cards only; what cannot be read is left out.

A line warns when the shaders were not ready, when some were compiled during the run, or when the driver or other programs were busy: run it again.

The p95 and p99 frame times are in the copied summary and in the export. When Indica Flow ran, the export gives both: `fps_mean` for the game's own frames, `rendered_fps` for all of them.

**Copy the summary** and **Open the run folder** are in the run's menu. The note is under the run and can be changed at any time; a series or a comparison has one note for all its runs.

## Frame pacing

With frame generation, a high displayed FPS says little if the frames come two by two. The run therefore says how evenly they came, as a percentage.

- The frames are read in groups: one rendered frame and the frames generated before it. For each place in the group, the launcher takes the median gap to the frame before.
- The percentage is the smallest of these gaps against the largest: 100 % when all are equal.
- Frames that come less than half a step after the one before are **too close together**: the screen hardly shows the first one.
- The figure is in amber under 75 %, or when 15 % of the frames or more are too close together.

The smallest and the largest of these gaps stand under the figure.

> [!NOTE]
> The times are those at which the frames are handed to Windows for display. The driver and the screen can still move them a little. No figure when too few frames were generated, or when the generator presents its frames itself (FSR, XeSS): their times are then not known.

## Compare two runs

**Compare** puts two complete runs side by side, A and B, with the change of each figure, in points for the pacing: green or red when it is real, gray when it is smaller than the difference between two identical runs. Below, what differs (settings, resolution the game was really rendered at, driver, version, note), then each zone. When Indica Flow ran in only one of the two, it is among what differs; with **Indica Flow in F9** on, a line says which.

A run made by a version that did not note every setting is never said to have the same settings as another: Compare says that some are unknown, and it is not grouped.

When both runs have screenshots of the same places, they follow in pairs. **Compare blind** shows two of them, left and right in a random order, and asks which one you prefer; the settings show after the answer. Votes are kept with the two runs, and Compare counts them.

## Compare settings

1. **Compare settings…**, on **Compare**, takes 2 to 4 configurations. The first one is your settings.
2. For each, choose the upscaling, frame generation, ray tracing and output resolution.
3. **Zones**: **2 zones**, enough to rank settings, or all of them.
4. **Start the comparison**. The launcher restarts the game for each configuration.
5. The result ranks them on the rendered frames; the frames shown with frame generation are beside them, and those by Indica Flow with **Indica Flow in F9** on.
6. **Apply** writes a configuration to the game's settings. Until then, yours do not change.

## Screenshots

On the first measured pass of each zone, the engine takes a screenshot a quarter into the flight (noon) and three quarters into it (night): the same spot on every PC and in every version. A click enlarges one; **Open in the viewer** passes it to Windows.

They stay in the run's folder (`shots\`), and never go into a report. Past 100 runs or 2 GB, the launcher deletes the oldest runs at its start, screenshots included, never one from the last seven days: copy the folder of a run you want to keep.

## Sessions

**Sessions** lists the last games: when each one started, with which settings, how it ended and how long it lasted. **Log** opens the log of the running game, or of the last one.

## Your results stay on this PC

Nothing is sent, not even automatically. Each run keeps its files in `%APPDATA%\Indica\benchmarks\<date>`. To share a result, use **Copy the summary**, **Export (CSV)**, or **Report a problem** in Help, whose **Last benchmark run** part holds the run's logs and results, and attach the file yourself to your message.

## When a run stops

The run says what happened, where (before the open world, during the warm-up lap, or in a zone) and what to do; when the benchmark stops a run, it also gives its code, for a report. Zones measured before the stop are shown for information only.

| Message | What to do |
| --- | --- |
| The game froze for … s: the benchmark lost its route and stopped the run | run it again: what was prepared is kept, and the next run usually goes through. If it stops in the same zone again, this PC is too slow there: lower the graphics settings |
| The game froze at a checkpoint: the run does not count | run it again |
| The benchmark stopped the run | follow the line under it: free disk space, or run it again; if it stops at the same place, save a report |
| The engine could not stream the world fast enough: the benchmark stopped the run | a limit of the engine at that speed, most often on the fast drive, not a crash: run it again, or lower the graphics settings |
| The benchmark module could not set itself up | reinstall Indica; if it happens again, save a report |
| The game froze: no frame for 12 s / Flight stuck / Route stuck | the game was stopped: run it again; if it stops at the same place, save a report |
| The game did not reach the open world in 5 minutes | the same |
| Run stopped before the end | run it again for a complete result |
| The run's frame data could not be read: no result | run it again; if it happens again, save a report |
| The game's save failed: its error screen covers the picture | a program is probably watching the folder (sync, antivirus): exclude `%APPDATA%\Indica\benchmarks`, then run it again |
| The game closed before the end | run it again and leave the game open: it closes by itself at the end |
| The game crashed | save the error report that opens, then run it again |
| The benchmark's hook could not start | the hook did not load into the game within 90 s, or the engine refused it: close any program that injects itself into games (a trainer, an overlay, a ScriptHook started apart), then start the benchmark again. The details are in the run folder |

For the report itself: [Logs and crash reports](crash-reports.md).
