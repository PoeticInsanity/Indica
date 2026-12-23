# Overlay

`Docs / In-game menu (F10) / Overlay`

What shows over the game while you play: the performance panel (F9), the alerts and the shader preparation sign.

**On this page:** [The panel and its keys](#the-panel-and-its-keys) · [What the panel tells](#what-the-panel-tells) · [Appearance](#appearance) · [Advanced panel sections](#advanced-panel-sections) · [Benchmark and measuring](#benchmark-and-measuring)

## The panel and its keys

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Performance panel** | Shows it over the game. | Off, On | Off | at once |
| **Opens on** | The view shown first. | Simple, Advanced | Simple | at once |
| **Panel position** | The corner of the screen. | Top left, Top right, Bottom left, Bottom right | Top left | at once |
| **Large FPS figure** | The frame rate written large. The other one stands beside it while frame generation runs. | Displayed, Rendered | Displayed | at once |
| **Panel key** | Shows one view, then the other, then hides the panel. | a key | F9 | at once |
| **Advanced panel key** | Goes straight to the advanced view. Keys the game uses are refused. | a key | Insert | at once |
| **Performance alerts** | Auto: a short message when VRAM or PC memory runs low, with what to change. Always: what limits the frame rate also stays bottom right. F11 hides them. | Off, Auto, Always | Auto | at once |
| **Shader preparation indicator** | Bottom right, only while shaders are prepared during play. | Off, On | On | at once |

While the menu is open, the panel keeps its place if it fits beside it; otherwise it comes back when you close the menu, and this page shows it in small. Hold C, or LT on the controller, to see it at its place and in its size while you change them; with the panel in a bottom corner, the row you change moves to the top.

## What the panel tells

| On the panel | Meaning |
| --- | --- |
| The large figure | The FPS the screen shows, or the game's own without generated frames when **Large FPS figure** is on Rendered. |
| **rendered** | While frame generation runs: the frames the game itself draws each second. |
| **limit** | A frame rate limit holds the game. |
| The curve | The time between two frames of the game, the latest at the right. A spike is a hitch. The dotted line is 30 FPS. |
| **1% low** | The frame rate of the slowest frames, one in a hundred, over the last ten seconds. The closer to the large figure, the smoother the game. |
| **CPU**, **GPU** | The time the processor and the graphics card work on one frame. The orange one holds the frame rate back. Neither is orange when a limit holds it, or when it is not clear which one does. |
| **VRAM** | The video memory in use. Yellow when it is almost full, red when it is full. |
| The line below | What needs your attention: memory almost full and what to change, shaders being made, frame generation suspended and why. |

The advanced view adds:

| On the panel | Meaning |
| --- | --- |
| **0.1% low**, **longest**, **stutters** | The slowest frame in a thousand, the longest frame, and the frames that took more than twice the usual time, over the last ten seconds. |
| The thin mark on the CPU and GPU bars | The time a frame may take: that of the frame rate limit, else of the screen's refresh rate, else of 30 or 60 FPS. |
| The details of VRAM and RAM | The three largest uses of video memory, and what Coroq takes of the PC's memory. |
| The rendering steps | Each step from the render resolution to the screen, with the time DLSS 5 and frame generation take on the GPU. |
| The last line | Coroq's version, the console, the low latency mode, the processor, the graphics card and the time played. The driver's version is in the launcher's diagnostic export. |

A figure Coroq does not know is left out.

## Appearance

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Background opacity** | At 0%, the simple view has no background. The advanced view keeps at least 40%. | 0% to 100%, by 5 | 88% | at once |
| **Panel size** | For this panel and the benchmark's. Lowered by itself where the screen is too small. | 0.5× to 2× | 1× | at once |
| **Simple view background** | Off hides it and keeps your opacity for later. | Off, On | On | at once |
| **Top center bar** | Turns the simple view into a bar at the top. It goes back to the corner you chose if it is too wide. | Off, On | Off | at once |
| **Close simple view directly** | The panel key hides the simple view without going through the advanced one. | Off, On | Off | at once |
| **Shader preparation at launch** | How the preparation at the start shows. The badge leaves the game visible; the game runs with both. | Small badge, Full screen | Small badge | at once |

## Advanced panel sections

One switch for each part of the advanced view, all on by default and in force at once: **Frame pacing**, **Frame time graph**, **Processor**, **Graphics card**, **Memory**, **Rendering steps** and **PC and versions**.

## Benchmark and measuring

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Benchmark panel size** | During a benchmark, its panel takes the place of this one. Compact leaves only the time left on screen while it measures; Full shows the advanced view. The panel key switches between them, then hides the panel. | Compact, Full | Compact | at once |
| **Benchmark panel position** | Where it stands. | the four corners, Top center, Bottom center | Top left | at once |
| **Measure this session** | Writes frame times, shaders compiled and memory, minute by minute, in `%APPDATA%\Coroq\sessions`. Nothing leaves your PC. Shown in a game started from the launcher. | Off, On | Off | at once |
| **Limited by** | A reading, not a setting: what has held the frame rate back over the last 2 seconds (graphics card, processor, video memory, system memory, frame limit or shader preparation). | | | |
