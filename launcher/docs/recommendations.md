# Recommended settings

`Docs / Launcher / Recommended settings`

What the launcher chooses for your PC, how it chooses, and how to come back to it.

**On this page:** [What the launcher chooses](#what-the-launcher-chooses) · [On a game's page](#on-a-game-s-page) · [The six presets](#the-six-presets) · [Console and streaming memory](#console-and-streaming-memory) · [Cards with 6 GB](#cards-with-6-gb) · [Upscaling mode and frame generation](#upscaling-mode-and-frame-generation)

## What the launcher chooses

From the graphics card, its video memory and the PC's memory, the launcher works out three things for this PC: the console, the streaming memory, and the recommended settings behind its advice. Nothing is chosen while the card or the memory is unknown.

- **First start.** At the step **This PC**, the launcher sets the console of new games and the streaming memory. The next step, **Graphics**, asks which preset new games start with: **Series S**, **Series X**, **PS5 Pro**, **Ultra**, **Ultrawide** or **Ultrawide Max**. If you skip it, that is **Ultra**, marked **for this PC**. A game you have already played keeps its settings.
- **A game added later** starts with that same preset.
- **In the game**, the menu (F10) has the same presets, with the same values. See [Quick settings](f10-quick.md).

## On a game's page

**Game settings** opens on **Quick settings**, with one preset for all the graphics at the top.

- Choose **Ultra**, marked **for this PC**, or another built-in preset, to take those settings. **Undo** puts back what you had, until your next change.
- Change a setting the preset holds and its name becomes **Custom**, with where it comes from: **From Ultra, 2 settings changed**. **Revert** goes back to the preset; **Save** keeps your mix as a preset of your own.
- A preset holds the display mode, resolution, frame rate limit and graphics settings it names; what it does not name goes back to its default. The built-in **Series S**, **Series X** and **PS5 Pro** presets also select their Console. Your monitor, keys, sound, language and VRAM limit stay as they are.

**Overview** warns when the settings are too heavy for this card:

- the game runs without upscaling at 1440p or more, on a card that needs it (**No upscaling at 3840 × 2160**), unless your last game already held the target below;
- or your last game ran under 30 FPS with a setting heavier than recommended.

**Game settings**, beside the warning, opens the page where to change them. The cross closes it until the launcher restarts.

**Overview** also says when the game **may not fit in video memory**, with the estimate and what the card can give. **Reduce to fit** then changes as little as it takes, in this order, and stops as soon as the estimate no longer exceeds the card: DLSS 5, Ray Reconstruction, Frame Warp and the DLSS model, frame generation, the upscaling mode, and ray tracing last.

- The upscaling mode goes down to **Performance** at most, and never below a render height of 720 lines (540 on a card with 6 GB). It stays as it was when turning ray tracing off is enough by itself.
- When the upscaling mode or ray tracing would change, the warning names it before you click. Nothing changes without that click, and **Undo** puts everything back.
- Turning ray tracing off frees 0.6 GB in Series S and 0.8 GB in Series X, measured on a GeForce in 1080p with DLSS Quality. It counts from the next launch.

## The six presets

The built-in presets, in list order. [Quick settings](f10-quick.md) has the same list in game.

| Preset | What you get |
| --- | --- |
| **Series S** | Same as on the Xbox Series S: Series S console profile and its own console values, no upscaling, no frame generation, full textures and the game's own 30 FPS frame rate. |
| **Series X** | Same image as on the Xbox Series X: Series X console profile and its own console values, no upscaling, no frame generation, full textures and the game's own 30 FPS frame rate. |
| **PS5 Pro** | Upstream 1.5.1-style native 1440p preset: DLAA, fixed 2× frame generation, 30 FPS cap and Series X console profile, with no display override (native 16:9); distinct from Ultrawide. |
| **Ultra**, for this PC | Indica's Ultra tuning for capable graphics cards: DLSS Quality, fixed 2× frame generation, Ray Reconstruction with raw reflections and shadows, full reflections, 16× anisotropy, full textures and the game's 30 FPS frame-rate cap. Title graphics options use their accurate effective levels, with no-op options set to their maximum. |
| **Ultrawide** | 32:9 borderless ultrawide preset with DLSS Quality, fixed 2× frame generation and Ultra's raw ray-reconstruction settings, set up for a 32:9 borderless screen (5120×1440; RTX 4090 hardware validation pending). |
| **Ultrawide Max** | Ultra's corrected title settings with DLSS Quality, fixed 2× frame generation, Ray Reconstruction with raw reflections and shadows, full reflections, 16× anisotropy and full textures, set up for a 32:9 borderless ultrawide screen (5120×1440; title resolution 2560×1440) with the game's 30 FPS frame-rate cap. Requires a 32:9 display for the intended picture; other screens show it fitted with bars. Hardware validation pending. |

## Console and streaming memory

| Video memory and memory | Console | Streaming memory |
| --- | --- | --- |
| 16 GB and 32 GB or more | Series X | **Game's own** |
| 12 GB and 32 GB or more | Series X | 5,000 MB |
| 8 GB and 16 GB or more | Series S | **Game's own** |
| Less | Series S | 3,500 MB |

- A Radeon RX 6000 or 7000 needs 16 GB of video memory for Series X.
- Laptop cards, integrated graphics, the GeForce RTX 20, the Radeon RX 9060 and RX 9070 GRE, and Intel Arc cards get Series S: they run it more smoothly.
- Under 10 GB of video memory, Series X exceeds the card's memory: textures come back from the PC's memory in every frame, and the game slows down. The game's page says so, with **Switch to Series S**. Its cross removes the line for good.
- Without Resizable BAR, the streaming memory and the texture detail follow the next lower size of video memory: 16 GB counts as 12, 12 as 10, 10 as 8, 8 as 6. A 12 GB card without it gets 4,000 MB on Series X.
- The memory is the one installed in the PC, even when the processor's own graphics keeps up to 3 GB of it from Windows, as on many laptops. Beyond 3 GB, what Windows can use counts.
- A streaming memory you choose stays yours. The one the launcher sets follows its choice at each start. Both are in **Game settings** › **Graphics** › **Memory**, for all your games.

> [!NOTE]
> Each console has its own shaders. They are prepared the first time the game is set to it; going back to the other console finds its shaders ready.

## Cards with 6 GB

GeForce RTX 2060, RTX 3050 6 GB, GTX 1660, Arc A380. Windows leaves a game a little more than 5 GB of VRAM on such a card, less with a browser open. For these cards the launcher sets the **Series S** console and 3,500 MB of streaming memory, and its advice is lighter.

- New games still start with **Ultra**, which keeps its approved profile and full textures. Choose **Series S** for the console profile with no upscaling, or save your own preset.
- In the game, when VRAM is full, the engine keeps the render targets and the ray tracing structures there, and moves textures and the game's buffers to RAM first.

`COROQ_SIX_GB_CARD=0`, set before the launcher starts, gives such a card the settings and the rules of an 8 GB one.

## Upscaling mode and frame generation

The built-in presets keep their fixed profiles. For its advice and warnings, the launcher works out recommended values for this PC from the card and from any measured game. The base is the frame rate without frame generation. The launcher picks the sharpest upscaling mode whose base holds the target.

1. **Target.** 45 FPS on Series X, where the game runs at 60, and 30 on Series S. Where the game's own rate is 30, a base of 28.5 counts as holding it.
2. **Modes.** From the sharpest: Quality, Balanced, Performance, and DLAA (native with FSR) once a game has been measured on a card of more than 8 GB. Only the modes that render 720 lines or more: at 1080p, Quality or DLAA. A card with 6 GB goes down to 540 lines: at 1080p, Performance too. Never Ultra performance.
3. **Choice.** The sharpest mode whose base reaches the target. A sharper mode also stays when its base is 30 or more and the lightest mode would gain less than 10%. Otherwise, the lightest mode allowed.
4. **Frame generation.** ×2 only when a game has been measured, the chosen mode's base is between 40 and 45, and the card makes ×2 and has more than 8 GB. Otherwise off, and never on Series S.

Where the base comes from:

- **After a game on this card**: the base measured in your last game, over 2 minutes or more of play in the world (menus and loading screens left out), on the console the launcher chose, and with ray tracing on when it is recommended. The other modes are calculated from it.
- **Before that**: an estimate for the card's family, from benchmark results. Integrated graphics have their own estimate, and a card outside the list goes by its VRAM.

Either way, the base is never counted above the game's own frame rate. After a game, the measure can update the launcher's advice for this PC.
