# Overlay

`Docs / In-game menu (F10) / Overlay`

What shows over the game while you play: the performance panel (F9), the alerts and the shader preparation sign.

**On this page:** [The panel and its keys](#the-panel-and-its-keys) · [What the panel tells](#what-the-panel-tells) · [Appearance](#appearance) · [Advanced panel sections](#advanced-panel-sections) · [Benchmark and measuring](#benchmark-and-measuring)

## The panel and its keys

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Performance panel** | Shows it over the game. | Off, On | Off | at once |
| **Opens on** | The view shown first. | Simple, Advanced | Simple | at once |
| **FPS only in simple view** | Leaves only the FPS in the simple view: no graph, no CPU and GPU times, no memory, no advice. While frame generation is on, the other figure stays below, smaller. | Off, On | Off | at once |
| **Panel position** | The corner of the screen. | Top left, Top right, Bottom left, Bottom right | Top left | at once |
| **Large FPS figure** | The FPS shown large in the panel. The other figure is smaller, while frame generation is on. | Displayed, Rendered | Displayed | at once |
| **Indica Flow in F9** | The frames of [Indica Flow](f10-graphics.md) always count in the FPS and the 1% low. On, the panel says how many come from it, or why it is paused; so does the launcher's Performance tab. | Off, On | Off | at once |
| **Panel key** | Shows one view, then the other, then hides the panel. | a key | F9 | at once |
| **Advanced panel key** | Goes straight to the advanced view. Game keys can't be used. | a key | Insert | at once |
| **Performance alerts** | Auto: a short message when VRAM or PC memory runs low or the game's drive stops responding, with what to do. Always: what limits the frame rate also stays bottom right. F11 hides them. | Off, Auto, Always | Auto | at once |
| **Shader preparation indicator** | Bottom right, only while shaders are prepared during play. | Off, On | On | at once |

While the menu is open, the panel keeps its place if it fits beside it. If its view is too wide, the simple view stands there until you close the menu, unless the screen is too small; this page shows your view in small. Hold C, or LT on the controller, to see it at its place and in its size while you change them; with the panel in a bottom corner, the row you change moves to the top.

## What the panel tells

| On the panel | Meaning |
| --- | --- |
| The large figure | The FPS the screen shows, or the game's own without generated frames when **Large FPS figure** is on Rendered. |
| **rendered** | While frame generation is on: the frames rendered each second, the game's own and those of Indica Flow. |
| **33 + 33 Indica Flow** | With **Indica Flow in F9** on, while it runs: the frames of the game itself, then those it adds. The two make the large figure. With frame generation, its part is beside the rendered frames. |
| **limit** | The frame rate limit caps the FPS. |
| **VRR limit** | The FPS limit for VRR caps the FPS. |
| The graph | The time between two frames of the game, the latest on the right. A spike is a stutter. The dotted line is 30 FPS. |
| **1% low** | The frame rate of the slowest frames, one in a hundred, over the last ten seconds. The closer to the large figure, the smoother the game. |
| **CPU**, **GPU** | The time the CPU and the GPU spend on one frame. The one that limits FPS is in orange. Neither is when something else limits them (an FPS limit, the memory), or when it is not clear which one does. |
| **VRAM** | The video memory in use. Yellow when it is almost full, red when it is full. |
| **latency** | The time from the moment the game reads your controller, keyboard or mouse to the moment the frame made with it goes to the screen, averaged over a second. The controller's own delay, the screen's and the time the frame waits for it are not in it; that wait is longer with **Allow tearing** off. **estimated latency** means that the last part is worked out, because the frame generation of the graphics card's maker shows the frames itself. |
| The line below | What needs your attention: memory almost full and what to change, shaders being compiled, frame generation suspended and why. |

The advanced view adds:

| On the panel | Meaning |
| --- | --- |
| **0.1% low**, **longest**, **stutters** | The slowest frame in a thousand, the longest frame, and the frames that took more than twice the usual time, over the last ten seconds. |
| The thin mark on the CPU and GPU bars | The time a frame may take: that of the frame rate limit, else of the screen's refresh rate, else of 30 or 60 FPS. |
| The details of VRAM and RAM | The three largest uses of video memory, and what Indica takes of the PC's memory. |
| The rendering steps | Each step from the render resolution to the screen, with the time DLSS 5 and frame generation take on the GPU. With **Indica Flow in F9** on, it stands right after the game's render, with the frames it adds each second, **+33 FPS**; dimmed, it is on but paused. When the row is too narrow for every step, the paused one is left out. |
| The line **Indica Flow** | With **Indica Flow in F9** on: why it adds no frames right now, in the words of its row in F10. Empty while it runs: the step says what it adds. When the rendering steps are hidden, the line says it in their place. Neither is there when Indica Flow is Off. |
| The last line | Indica's version, the console, the low latency mode, the processor, the graphics card and the time played. The driver's version is in the launcher's diagnostic export. |

A figure Indica does not know is left out.

## Appearance

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Background opacity** | At 0%, the simple view has no background. The advanced view keeps at least 40%. | 0% to 100%, by 5 | 88% | at once |
| **Panel size** | For this panel and the benchmark's. Reduced if the screen is too small. | 0.5× to 2× | 1× | at once |
| **Simple view background** | Off hides it and keeps your opacity for later. | Off, On | On | at once |
| **Top center bar** | Turns the simple view into a bar at the top. It goes back to the corner you chose if it is too wide. | Off, On | Off | at once |
| **Close simple view directly** | The panel key hides the simple view without going through the advanced one. | Off, On | Off | at once |
| **Shader preparation at launch** | How shader preparation appears when the game starts. The badge keeps the game visible; the game runs in both modes. | Small badge, Full screen | Small badge | at once |

## Advanced panel sections

One switch for each part of the advanced view, all on by default and in force at once: **Frame pacing**, **Frame time graph**, **Processor**, **Graphics card**, **Memory**, **Rendering steps** and **PC and versions**. The simple view does not change.

## Benchmark and measuring

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Benchmark panel size** | During a benchmark, its panel replaces this one. Compact shows only the time left while measuring; Full shows the advanced view. The panel key switches between them, then hides the panel. | Compact, Full | Compact | at once |
| **Benchmark panel position** | Where it stands. | the four corners, Top center, Bottom center | Top left | at once |
| **Measure this session** | Writes frame times, shaders compiled and memory, minute by minute, in `%APPDATA%\Indica\sessions`. Nothing leaves your PC. Shown in a game started from the launcher. | Off, On | Off | at once |
| **Limited by** | For information only: what limited the frame rate over the last 2 seconds (GPU, CPU, VRAM, RAM, frame rate limit, FPS limit for VRR or shader preparation). | | | |
