# Quick settings

`Docs / In-game menu (F10) / Quick settings`

One preset for all the graphics, then the settings players change most.

**On this page:** [Preset](#preset) · [After a pick](#after-a-pick) · [The rows](#the-rows)

## Preset

**Preset** sets the graphics in one choice. Select it to open the list; ← → step through the built-in ones.

| Preset | What you get |
| --- | --- |
| **Console** | Same image as the console: no upscaling, no generated frames, full textures and the game's own frame rate. Heavy on most PCs. |
| **Balanced**, for this PC | A sharp image that stays smooth on this graphics card: its best upscaler, ray tracing where the card supports it, textures that fit its VRAM. It follows the launcher's [recommended settings](recommendations.md). On a card with 6 GB, **Performance** is the one marked for this PC. |
| **Quality** | For a card with power to spare: upscaling in Quality, or at native size up to 1080p, shadows and ray tracing on High, no generated frames, full textures from 10 GB of video memory. What you already set higher stays. |
| **Performance** | Higher FPS: upscaling in Performance, lighter shadows and ray tracing, draw distance at 80%, crowd and traffic at 70%. A card that generates frames and has more than 8 GB also gets frame generation ×2, with **Automatic generation**. |
| **FPS first** | More FPS without generated frames, for a less sharp image: no ray tracing, upscaling in Performance, light shadows and reflections, draw distance at 70%, crowd and traffic at 50%. A card with less than 7 GB keeps ray tracing: without it, the render targets there no longer share their VRAM. |
| **PS5 Pro** | Close to what a PS5 Pro shows: 2560 × 1440 at native size, with ray tracing. The game runs at 30 FPS and frame generation doubles it. Listed when the console is Series X. |
| **RTX 5090 Ultra HQ, DLAA** and **RTX 5090 Ultra HQ, DLSS** | Every setting at its highest for a 4K HDR screen, at native size or with DLSS Quality, and frame generation ×2. They also turn on HDR, DLSS 5 and Frame Warp; the last two are experimental. Listed on a desktop RTX 5090 only. |
| Your own | The presets you saved, here or in the launcher. |

- The frame rate limit stays yours. Only **Console**, which puts the game's own rate back, and **PS5 Pro** change it.
- **Console**, **Balanced**, **Quality**, **Performance** and **FPS first** change rows of [Graphics](f10-graphics.md) only. The others also change [Display](f10-display.md), and the RTX 5090 ones [System](f10-system.md) too.
- Ray tracing changes at the next launch: the bar at the bottom of the menu says when a preset waits for it.

## After a pick

- **Undo** (Delete, or X on the controller) puts back what you had. It stands beside the name until your next change.
- Change one of the rows a preset sets and the name becomes **Custom**, with the count: "From Quality, 2 settings changed".
- **Revert** (Delete, or X) goes back to the preset.
- **Save** (S, or Y) keeps your settings as a preset of your own, named after what it holds, such as "DLSS Quality, 1440p". The launcher lists it too, and that is where you rename or delete it.

## The rows

They are the rows of the other pages, shown here again: a change made on one side shows on the other.

| Row | In short | Described in |
| --- | --- | --- |
| **Display mode** | A window or the whole screen | [Display](f10-display.md) |
| **Resolution** | The resolution sent to the screen | [Display](f10-display.md) |
| **Frame rate limit** | The most frames shown per second | [Graphics](f10-graphics.md#frame-rate-and-latency) |
| **Limit applies to** | The displayed FPS or the rendered FPS | [Graphics](f10-graphics.md#frame-rate-and-latency) |
| **Upscaling** | Renders at a lower resolution, then upscales: the largest gain in FPS | [Graphics](f10-graphics.md#upscaling) |
| **Upscaling mode** | Lower: higher FPS, softer image | [Graphics](f10-graphics.md#upscaling) |
| **Frame generation** | Adds frames between those the game renders | [Graphics](f10-graphics.md#frame-rate-and-latency) |
| **Ray tracing** | Ray-traced shadows, reflections and indirect lighting | [Graphics](f10-graphics.md#lighting) |
| **Texture detail** | One or two levels down when video memory runs short | [Graphics](f10-graphics.md#detail) |
| **HDR** | For a screen with HDR on in Windows | [Display](f10-display.md#brightness-and-color) |
