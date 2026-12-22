# Performance panel

`Docs / In-game menu (F10) / Performance panel`

What the performance panel shows over the game, and its keys. F9 opens it, shows its other view, then hides it.

## What it tells

| On the panel | Meaning |
| --- | --- |
| The large figure | The frames per second the screen shows. |
| **rendered** | While frame generation runs: the frames the game itself renders each second. |
| **limit** | A frame rate limit holds the game. |
| The curve | The time between two frames of the game, the latest at the right. A spike is a hitch. The dotted line is 30 FPS. |
| **1% low** | The frame rate of the slowest frames, one in a hundred, over the last thousand frames (ten seconds at least). The closer to the large figure, the smoother the game. |
| **CPU**, **GPU** | The time the processor and the graphics card work on one frame of the game. The orange one holds the frame rate back. None is orange when a limit holds it. |
| **VRAM** | The video memory in use. Yellow when it is almost full, red when it is full. |
| The line below | What needs your attention: memory almost full and what to change, shaders being made, frame generation suspended and why. |

The advanced view adds:

| On the panel | Meaning |
| --- | --- |
| **0.1% low**, **longest**, **hitches** | The slowest frame in a thousand, the longest frame, and the frames that took more than twice the usual time, over the same frames. |
| The thin mark on the CPU and GPU bars | The time a frame may take: that of the frame rate limit, else of the screen's refresh rate, else of 30 or 60 FPS. |
| VRAM and RAM details | The three largest uses of video memory, and what Coroq takes of the PC's memory. |
| The picture path | Each step from the size the game renders to the screen, with the time DLSS 5 and frame generation take on the card. |
| The last line | Versions, console, processor, graphics card and driver: what support asks for. A screenshot of this view is enough. |

A figure Coroq does not know is left out.

## Settings

| Setting | Choices | Default | Applies | |
| --- | --- | --- | --- | --- |
| **Performance panel** | Off, On | Off | at once | Shows the performance panel over the game. |
| **Opens on** | Simple, Advanced | Simple | at once | The panel key then moves on to the other view. |
| **Large figure** | Displayed, Rendered | Displayed | at once | The rate written large. The other one is written smaller while frame generation runs. |
| **Panel position** | Top left, Top right, Bottom left, Bottom right | Top left | at once | |
| **Background opacity** | 40% to 100%, by 5 | 88% | at once | |
| **Panel key** | a key | F9 | at once | Shows one view, then the other, then hides. |
| **Advanced panel key** | a key | Insert | at once | Game keys can't be used. |
| **Shader compiling indicator** | Off, On | On | at once | Bottom corner, only while shaders compile in play. |
| **Measure this game** | Off, On | Off | at once | Frame times, shaders compiled and memory, minute by minute, in the game's session folder on this PC (`%APPDATA%\Coroq\sessions`). Only in a game started from the launcher. |
| **Frame pacing**, **Frame time graph**, **Processor**, **Graphics card**, **Memory**, **Picture path**, **PC and versions** | Off, On | On | at once | The sections of the advanced panel. |
