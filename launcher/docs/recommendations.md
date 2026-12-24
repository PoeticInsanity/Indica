# Recommended settings

`Docs / Launcher / Recommended settings`

What the launcher chooses for your PC, how it chooses, and how to come back to it.

**On this page:** [What the launcher chooses](#what-the-launcher-chooses) · [On a game's page](#on-a-games-page) · [What the launcher recommends](#what-the-launcher-recommends) · [Console and streaming memory](#console-and-streaming-memory) · [Cards with 6 GB](#cards-with-6-gb) · [Upscaling mode and frame generation](#upscaling-mode-and-frame-generation)

## What the launcher chooses

From the graphics card, its video memory and the PC's memory, the launcher works out three things for this PC: the console, the streaming memory, and the picture settings it recommends. Nothing is chosen while the card or the memory is unknown.

- **First start.** At the step **This PC**, the launcher sets the console of new games and the streaming memory. The next step, **Look**, asks which preset new games start with, in this order: **Series S**, **Series X**, **Ultra** or **Ultrawide**. If you skip it, that is **Ultra**, the preset marked **for this PC**. A game you have already played keeps its settings.
- **A game added later** starts with that same preset, made for this PC.
- **In the game**, the menu (F10) has the same presets, with the same values. See [Quick settings](f10-quick.md).

## On a game's page

**Game settings** opens on **Quick settings**, with one preset for the whole picture at the top.

- **Ultra** is marked **for this PC** by default; choose it or another built-in preset from the list. **Undo** puts back what you had, until your next change.
- Change a setting the preset holds and its name becomes **Custom**, with where it comes from: **From Ultra, 2 settings changed**. **Revert** goes back to the preset; **Save** keeps your mix as a preset of your own.
- A built-in preset sets the values described in [Quick settings](f10-quick.md); the other preset rows go back to their default, and everything else stays as it is.

**Overview** warns when the settings are too heavy for this card:

- the game runs without upscaling at 1440 lines or more, on a card that needs it (**No upscaling at 3840 × 2160**), unless your last game already held the target below;
- or your last game ran under 30 FPS with a setting heavier than recommended.

**Game settings**, beside the warning, opens the page where to change them. The cross closes it until the launcher restarts.

## What the launcher recommends

The launcher works out these recommended values for this PC, keeps them in the `recommended` block of `graphics.json` and uses them for its warnings. A new game's settings start from them before the chosen preset is applied. The four built-in presets are described in [Quick settings](f10-quick.md).

| Setting | On this PC |
| --- | --- |
| **Upscaling** | DLSS on an NVIDIA RTX card, XeSS on an Intel card that takes it, FSR on the others |
| **Upscaling mode** | From the base frame rate, [below](#upscaling-mode-and-frame-generation) |
| **Frame generation** | Off, or ×2 when a measure on this PC calls for it, [below](#upscaling-mode-and-frame-generation) |
| **NVIDIA Reflex**, or the card's own latency option | On |
| **Ray tracing** | On with a card that has DXR 1.1, off on an Intel Arc |
| **Texture detail** | **Full** from 12 GB of video memory, **1 level down** from 8 GB, **2 levels down** below. A card of 8 GB stays at **1 level down** |
| Shadows and ray tracing quality | The game's own |
| **Draw distance**, **Crowd density**, **Traffic density** | 100% |

## Console and streaming memory

| Video memory and memory | Console | Streaming memory |
| --- | --- | --- |
| 16 GB and 32 GB or more | Series X | **Game's own** |
| 12 GB and 32 GB or more | Series X | 5,000 MB |
| 8 GB and 16 GB or more | Series S | **Game's own** |
| Less | Series S | 3,500 MB |

- A Radeon RX 6000 or 7000 needs 16 GB of video memory for Series X.
- Laptop cards, the GeForce RTX 20, the Radeon RX 9000 and Intel Arc cards get Series S: they run it more smoothly.
- Without Resizable BAR, the streaming memory and the texture detail follow the next lower size of video memory: 16 GB counts as 12, 12 as 10, 10 as 8, 8 as 6. A 12 GB card without it gets 4,000 MB on Series X.
- The memory is the one installed in the PC, even when the processor's own graphics keeps up to 3 GB of it from Windows, as on many laptops. Beyond 3 GB, what Windows can use counts.
- A streaming memory you choose stays yours. The one the launcher sets follows its choice at each start. Both are in **Game settings** › **Graphics** › **Memory**, for all your games.

> [!NOTE]
> Each console has its own shaders. They are prepared the first time the game is set to it; going back to the other console finds its shaders ready.

## Cards with 6 GB

GeForce RTX 2060, RTX 3050 6 GB, GTX 1660, Arc A380. Windows leaves a game a little more than 5 GB of such a card, less with a browser open. What the launcher recommends for such a card is lighter:

- **Series S** console profile, and an output of 1080 lines at most, whatever the screen;
- the **Performance** upscaling mode for the recommended picture (960 × 540 to draw at 1080p), textures two levels down and no frame generation;
- **new games still start with the preset chosen at first start — Ultra by default.** Ultra keeps its fixed values (DLSS Quality, full textures, no automatic cut).

Every one of these stays yours to change. In the game, when the card is full, the engine keeps on it what is drawn into and the ray tracing structures, and moves textures and the game's buffers to the PC's memory first.

`COROQ_SIX_GB_CARD=0`, set before the launcher starts, stops the recommended upscaling mode from going down to 540 lines on a card with 6 GB; the card still follows the rest of its memory's rules.

## Upscaling mode and frame generation

The base is the frame rate without frame generation. The launcher picks the sharpest upscaling mode whose base holds the target.

1. **Target.** 45 FPS on Series X, where the game runs at 60, and 30 on Series S. Where the game's own rate is 30, a base of 28.5 counts as holding it.
2. **Modes.** From the sharpest: Quality, Balanced, Performance, and DLAA (native with FSR) once a game has been measured on a card of more than 8 GB. Only the modes that render 720 lines or more: at 1080p, Quality or DLAA. A card with 6 GB goes down to 540 lines: at 1080p, Performance too. Never Ultra Performance.
3. **Choice.** The sharpest mode whose base reaches the target. A sharper mode also stays when its base is 30 or more and the lightest mode would gain less than 10%. Otherwise, the lightest mode allowed.
4. **Frame generation.** ×2 only when a game has been measured, the chosen mode's base is between 40 and 45, and the card makes ×2 and has more than 8 GB. Otherwise off, and never on Series S.

Where the base comes from:

- **After a game on this card**: the base measured in your last game, over 2 minutes or more of play in the world (menus and loading screens left out), on the console the launcher chose, and with ray tracing on when it is recommended. The other modes are worked out from that measure.
- **Before that**: an estimate for the card's family, from benchmark results. A card outside the list goes by its memory.

Either way, the base is never counted above the game's own frame rate. After a game, the measure can change the picture settings the launcher recommends; the warnings and new games use the new values.
