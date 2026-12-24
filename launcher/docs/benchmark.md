# Benchmark and results

`Docs / Benchmark and results`

Everything the launcher measures is on the **Performance** tab of a game's page: the figures of a running game, the benchmark and its runs, two runs side by side, and the past sessions.

**On this page:** [Live](#live) · [The benchmark](#the-benchmark) · [Start a run](#start-a-run) · [During the run](#during-the-run) · [Runs](#runs) · [A run](#a-run) · [Frame pacing](#frame-pacing) · [Compare two runs](#compare-two-runs) · [Compare settings](#compare-settings) · [Captures](#captures) · [Sessions](#sessions) · [Your results stay on this PC](#your-results-stay-on-this-pc) · [When a run stops](#when-a-run-stops)

## Live

**Live** comes first while the game runs, and only then. It shows the figures of the in-game panel in the launcher's window, for a second screen: the frame rate, a graph of the frame times over the last minute or the last ten, and what the processor, the graphics card and their memory are doing. The part that holds the frame rate back is in orange. The 1% and 0.1% lows cover the last thousand frames, ten seconds at least.

The in-game panel does not need to be shown. The game sends the figures only while this view is on the screen: nothing is computed when the tab is hidden or the window minimized. During a benchmark, the card of the run replaces it. A game started before an update of Indica may not send its figures: the view then says so, and F9 shows them in the game.

## The benchmark

Made by enzo_frnt and its team (GPL-3.0 license), adapted for Indica. A scripted camera flies six zones, at noon then at 22:00, the same on every PC: Island road, Downtown, Coast, Port road, House and Fast drive. Each run starts a new game straight into the open world: no save is used, and yours are never read. At the end the game closes by itself and the run opens on the tab.

Prepare the game's shaders first. A run started before they are ready counts the stutters of the shaders built on the way: the launcher says so, offers to prepare them and then start by itself, and marks a run started anyway. A marked run is never compared with prepared ones.

## Start a run

**Run the benchmark**, on the **Performance** tab, opens the choices.

| Setting | Choices | What it does |
| --- | --- | --- |
| **Settings** | **Yours**, **Card at its limit**, **Processor at its limit** | the game's settings during the run, below |
| **Runs** | 1, 2, 3, 4, 5, 10 | the route flown that many times in the same game; the series gives the mean and the spread |
| **Lap first** | off by default | one unmeasured lap first: steadier results. Without it, two runs can differ by up to 3 % |
| **No panel** | on or off | nothing is drawn over the measured pictures; the progress stays in the launcher |
| **Note** | free text, 500 characters | an overclock, an undervolt, what ran beside the game |

The duration comes from this PC's earlier runs once there are some. A line warns when other programs use more than 15 % of the processor: close them first.

| Settings | What the run uses |
| --- | --- |
| **Yours** | the game's settings as you set them |
| **Card at its limit** | the same on every PC: native 4K, ray tracing where the card has it, no upscaler, no frame rate limit |
| **Processor at its limit** | the same on every PC: 1280 × 720, the upscaler in Performance (DLSS on an RTX card, FSR otherwise), ray tracing off, no frame rate limit |

**Card at its limit** and **Processor at its limit** run in Series X, without frame generation, with Reflex off, from a copy of your settings: yours are back for the next game. When the game is set to Series S, its Series X shaders have to be ready too: the launcher says so before the run.

## During the run

> [!WARNING]
> Do not open a menu or switch windows: a faded screen stops the run.

- **Runs** shows the run at its top: the zones done and the one in progress, the frames rendered now and those over 100 ms. The green button above says how long is left. The game shows its progress too, unless **No panel** is on.
- When the game waits for something the benchmark cannot do, an amber line says what, with **Switch to the game**.
- Your mods and script hooks are set aside for the run and back for the next game. Programs that inject themselves on their own (a trainer, an overlay, a ScriptHook started apart) stay: close them before. See [Mods](mods.md).
- **Stop the game** ends the run. In a series, finished runs are kept and the one in progress is dropped.

## Runs

**Runs** lists the runs of this PC, the newest first, with a graph of the runs that share the newest one's settings.

- Runs of one day with the same settings, card and driver are grouped, with their mean and spread. An amber sign marks a group whose runs differ too much for the mean to say anything.
- A series, a comparison of settings and the sweeps of the [command line](cli.md) and of AI agents are groups too. Click a group's title to open it.
- Tick two runs, then **Compare the two**.
- Interrupted runs stay hidden until **Show interrupted**.
- The menu beside **Run the benchmark** exports every run (CSV) and opens their folder.

## A run

| Figure | Meaning |
| --- | --- |
| **Rendered** | the frames the game itself rendered, a second |
| **Displayed** | with frame generation, the pictures shown a second |
| **Pacing** | with frame generation, how evenly they came, [below](#frame-pacing) |
| **1% low**, **0.1% low** | the frame rate of the slowest frames |
| **Frames over 100 ms** | the hitches you see, with the longest |

Under **Rendered**, the change from the previous run with the same settings, card and driver, or "same as the last run" when it is smaller than the difference between two identical runs (1 % after an unmeasured lap, 3 % without it).

**Frame times** draws every zone, with its frame rate and what held it back: the graphics card, the processor, a memory or the frame rate limit. Point at the curve to read it. **Settings** and **Conditions** say what the run was measured with: route, version, driver, card clock, video memory peak, other programs, power plan. The clock is read on NVIDIA cards only; what cannot be read is left out.

A line warns when the shaders were not ready, when some were built during the run, or when the driver or other programs were busy: run it again.

The p95 and p99 frame times are in the copied summary and in the export.

**Copy the summary** and **Open the run folder** are in the run's menu. The note is under the run and can be changed at any time; a series or a comparison has one note for all its runs.

## Frame pacing

With frame generation, a high displayed rate says little if the pictures come two by two. The run therefore says how evenly they came, as a percentage.

- The pictures are read in groups: one rendered frame and the pictures generated before it. For each place in the group, the launcher takes the median gap to the picture before.
- The percentage is the smallest of these gaps against the largest: 100 % when all are equal.
- Pictures that come less than half a step after the one before are **stuck together**: the screen hardly shows the first one.
- The figure is in amber under 75 %, or when 15 % of the pictures or more are stuck together.

The smallest and the largest of these gaps stand under the figure.

> [!NOTE]
> The times are those at which the pictures are handed to Windows for display. The driver and the screen can still move them a little. No figure when too few pictures were generated, or when the generator presents its pictures itself (FSR, XeSS): their times are then not known.

## Compare two runs

**Compare** puts two complete runs side by side, A and B, with the change of each figure, in points for the pacing: green or red when it is real, gray when it is smaller than the difference between two identical runs. Below, what differs (settings, driver, version, note), then each zone.

When both runs have captures of the same places, they follow in pairs. **Compare blind** shows two of them, left and right in a random order, and asks which one you prefer; the settings show after the answer. Votes are kept with the two runs, and Compare counts them.

## Compare settings

1. **Compare settings…**, on **Compare**, takes 2 to 4 configurations. The first one is your settings.
2. For each, choose the upscaling, frame generation, ray tracing and output resolution.
3. **Zones**: **2 zones**, enough to rank settings, or all of them.
4. **Start the comparison**. The launcher restarts the game for each configuration.
5. The result ranks them on the frames the game renders; the pictures shown with frame generation are beside them.
6. **Apply** writes a configuration to the game's settings. Until then, yours do not change.

## Captures

On the first measured pass of each zone, the engine takes a capture a quarter into the flight (noon) and three quarters into it (night): the same spot on every PC and in every version. A click enlarges one; **Open in the viewer** passes it to Windows.

They stay in the run's folder (`shots\`), never go into a report, and are never cleaned up by the launcher.

## Sessions

**Sessions** lists the last games: when each one started, with which settings, how it ended and how long it lasted. **Log** opens the log of the running game, or of the last one.

## Your results stay on this PC

Nothing is sent, not even automatically. Each run keeps its files in `%APPDATA%\Indica\benchmarks\<date>`. To share a result, use **Copy the summary**, **Export (CSV)**, or **Report a problem** in Help, whose **Last benchmark run** part holds the run's logs and results, and attach the file yourself to your message.

## When a run stops

The run says what happened, where (before the open world, during the unmeasured lap, or in a zone) and what to do; when the benchmark stops a run, it also gives its code, for a report. Zones measured before the stop are shown for information only.

| Message | What to do |
| --- | --- |
| The game froze for … s: the benchmark lost its route and stopped the run | run it again: what was prepared is kept, and the next run usually goes through. If it stops in the same zone again, this PC is too slow there: lower the graphics settings |
| The game froze at a checkpoint: the benchmark refuses the run | run it again |
| The benchmark stopped the run | follow the line under it: free disk space, or run it again; if it stops at the same place, save a report |
| The engine could not stream the world fast enough: the benchmark stopped the run | a limit of the engine at that speed, most often on the fast drive, not a crash: run it again, or lower the graphics settings |
| The benchmark module could not set itself up | reinstall Indica; if it happens again, save a report |
| Game frozen: no picture for 12 s / Flight stuck / Route stuck | the game was stopped: run it again; if it stops at the same place, save a report |
| The game did not reach the open world in 5 minutes | the same |
| Run stopped before the end | run it again for a complete result |
| The run's pictures could not be read: no result | run it again; if it happens again, save a report |
| The game's save failed: its error screen covers the picture | a program is probably watching the folder (sync, antivirus): exclude `%APPDATA%\Indica\benchmarks`, then run it again |
| The game closed before the end | run it again and leave the game open: it closes by itself at the end |
| The game stopped on an error | save the error report that opens, then run it again |
| The benchmark's hook could not start | the hook did not load into the game within 90 s, or the engine refused it: close any program that injects itself into games (a trainer, an overlay, a ScriptHook started apart), then start the benchmark again. The details are in the run folder |

For the report itself: [Logs and crash reports](crash-reports.md).
