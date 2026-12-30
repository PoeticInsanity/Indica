# Graphics

`Docs / In-game menu (F10) / Graphics`

What to change for higher FPS, for a sharper image, or when VRAM runs low.

**On this page:** [Upscaling](#upscaling) · [Frame rate and latency](#frame-rate-and-latency) · [Lighting](#lighting) · [Detail](#detail) · [Advanced upscaling](#advanced-upscaling) · [Advanced frame generation](#advanced-frame-generation) · [Advanced ray tracing](#advanced-ray-tracing) · [The game's own settings](#the-game-s-own-settings) · [Frame pacing](#frame-pacing) · [Memory](#memory) · [Other game settings](#other-game-settings)

To the right of the title, two resolutions: the one the game renders at, then the one sent to the screen, for example 1712 × 960 → 2560 × 1440.

Upscaling, frame rate, light and detail stand on the page. Everything after them is in folds.

## Upscaling

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Upscaling** | Renders at a lower resolution, then upscales: higher FPS. Off: the game does its own upscaling, from its render scale; on Series S, FSR does it in the console's place. Only what this card supports is listed; on an RTX card, the help says why DLSS is missing. | Off, DLSS, FSR, XeSS | DLSS where the card has it, XeSS on Intel Arc, else FSR | short pause |
| **FSR version** | Shown with FSR. Auto: FSR 4 on Radeon RX 9000, FSR 3.1 on other cards. FSR 4 is sharper but costs more FPS, FSR 4 Light costs less. GeForce and Arc cards have FSR 4 Light only. The help names the version recommended for the card. A version the card cannot run is grayed out. On cards other than the Radeon RX 9000, the game uses FSR 3.1 while FSR 4's shaders are being prepared. If the driver refuses FSR 4, the game uses FSR 3.1 until you close it. | Auto, FSR 4, FSR 4 Light, FSR 3.1 | Auto | next launch |
| **Upscaling mode** | Sets the render resolution. Lower: higher FPS, softer image. DLAA is named Native AA without DLSS. A mode that breaks the image at this resolution is grayed out. | Ultra performance, Performance, Balanced, Quality, Ultra quality, DLAA (native), Custom | The one advised for the card | short pause |
| **Internal resolution** | Percentage of the output resolution, on each side. Shown with **Ultra quality** and **Custom**. | 33% to 100% | 75% | short pause |
| **Sharpening** | Sharpens the upscaled image. With DLSS: NIS, CAS (gentler on hard edges, with fewer halos) or RCAS (FSR's own filter). With FSR: RCAS or NIS; changing between the two waits for the next launch. With XeSS: NIS. | Off, then 1 to 10 for each filter | Off | at once |
| **Render scale (game's)** | The game's own scaling. Shown while **Upscaling** is off. | 1/2 to 1/1 | the game's | short pause |
| **Temporal anti-aliasing** | The game's own smoothing; 0 turns it off. Shown while **Upscaling** is off: DLSS, FSR and XeSS bring theirs. | 0, 1, 2 | 1, as on the console | short pause |

## Frame rate and latency

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Frame rate limit** | The most frames shown per second, generated ones included. The game sets 30 FPS, as on the console. | Set by the game, 20, 30, 40, 60, 75, 80, 90, 120, 144 FPS, Unlocked | Unlocked | at once |
| **Limit applies to** | What the limit counts while frames are generated. Displayed FPS: generated frames stay under it. Rendered FPS: it sets the base rate and generation adds frames on top. | Displayed FPS, Rendered FPS | Displayed FPS | at once |
| **Indica Flow** | Draws one more real frame between two frames of the game: the card draws the game's scene again, it does not make up a frame from two others. Also works together with frame generation (DLSS, FSR, XeSS), where there is enough VRAM; not yet with DLSS on RTX 20 and 30. Most useful when the processor limits the FPS; the controls may respond a little later. Auto: pauses where it would cost FPS and while XeSS generates frames, because both together gain hardly any FPS and the controls respond much later, and stays off on a card with 6 GB, or where your settings fill a card with 8, 10 or 12 GB. When a pause keeps coming back, Auto waits longer before it tries again: 16 minutes at most. On: without these pauses, unless a frame rate limit or V-Sync leaves the game fewer than 28.5 frames a second. When it is not running, the row says why. Works with every upscaler and with DLSS 5. DLSS 5 then works on the extra frames too, which costs the game more of its own: 25 a second in place of 40 on an RTX 5080 at 1440p with ray tracing, for 49 shown. It does not work with Frame Warp, nor with **Shared surface memory** set to On. With ray tracing, it stays off on NVIDIA and AMD cards with 6 or 11 GB, where it has not been tried yet. | Auto, On, Off | Auto | at once; next launch to turn it on in a game that started without it |
| **Minimum game frames** | How many of its own frames a second Indica Flow has to leave the game. Below this for two seconds, it pauses, unless it still adds many frames: 15 % more than the game alone, down to two under the minimum. Just above it, up to three more, it stays if it adds 10 %. It comes back where it would leave five more, or from the minimum on for 15 % more frames. Frames made by frame generation do not count. Where the game alone is just as slow, it stays. Shown when Indica Flow is on Auto. | 20, 24, 30, 35, 40 per second | 24 per second | at once |
| **Frame generation** | Adds frames between those the game renders. Keeps low latency on: Reflex on a GeForce card, Indica's own on the others. Dynamic follows the screen's refresh rate. | Off, ×2, ×3, ×4, ×5, ×6, ×8, Dynamic | Off | short pause |
| **Frame generator** | What makes those frames. Shown when this card has the choice. | DLSS, FSR, XeSS | DLSS where the card makes it, XeSS on Intel Arc, else FSR | short pause; to or from XeSS, next launch |
| **Automatic generation** | Suspends generation when the game drops below 30 FPS and resumes at 40, if video memory allows. | Off, On | Off | at once |
| **NVIDIA Reflex**, **AMD Anti-Lag 2** or **Intel XeLL** | Reduces input lag. The row is the one your card has. While XeSS generates frames, Intel XeLL does the work on every card; while FSR does, or DLSS on RTX 40 and 50, Indica's own low latency works, even when the row is off, unless Anti-Lag 2 or XeLL is at work. It was measured on a GeForce card alone so far: there is no figure for AMD or Intel. On a GeForce card, Indica's own low latency also replaces Reflex's wait when no frames are generated, and costs fewer FPS; Reflex takes over when a frame rate limit or the display caps the FPS. Boost keeps GPU clocks high in both cases. | Off, On, Boost | On with Reflex, Off with the other two | at once; turning on Anti-Lag 2 or XeLL the first time waits for the next launch |

What each card can add (the rows named here are in [Advanced frame generation](#advanced-frame-generation)):

| Card | Frame generation |
| --- | --- |
| RTX 50 | DLSS from ×2 to the most its driver allows, and Dynamic |
| RTX 40 | DLSS ×2, then ×3 to ×6 with **Unlock multiple frame generation** |
| RTX 20 and 30 | DLSS up to ×4 with **DLSS frame generation** |
| Intel Arc | XeSS from ×2 to ×4, as far as its driver allows |
| Any card | FSR ×2, and XeSS ×2, or up to ×4 with **XeSS FG ×3 and ×4** |

- Expect more latency and artifacts when the game renders under 40 FPS before generation, at ×6 or more on an RTX 20, 30 or 40, and on a card with 8 GB of VRAM or less. The menu warns you when one of these applies.
- With **Upscaling** off, DLSS frame generation makes the game render at the resolution of DLSS Quality.

## Lighting

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Ray tracing** | Off lowers the GPU load: sun shadows then use the game's shadow maps, and interiors lose their indirect lighting. Locked on a card without DXR 1.1. | Off, On | On | next launch |
| **Ray tracing quality** | Sets the first six rows of [Advanced ray tracing](#advanced-ray-tracing) together. Mixed when they differ. | Low, Medium, High, Ultra | the game's | next launch |
| **DLSS Ray Reconstruction** | Less grain in ray-traced shadows and lighting, at a cost in frame rate. Reflections hardly change: for those, see **Full-resolution reflections**, in [Advanced ray tracing](#advanced-ray-tracing). NVIDIA RTX, with DLSS. Locked without ray tracing. | Off, On | Off | at once |
| **AMD FSR Ray Regeneration** | Replaces the row above on Radeon RX 9000, with FSR. Experimental: watch for blur or ghosting in shadows and reflections. Locked without ray tracing. | Off, On | Off | at once |
| **Fallback lighting without RT** | A uniform light indoors, and outdoors where the game's own indirect light is darker. Off keeps only the game's own. Shown without ray tracing. | Off, On | On | next launch |

## Detail

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Texture detail** | Each level down frees video memory at once. Many of the closest textures keep full detail. | Full, 1 level down, 2 levels down | Full | at once |
| **Anisotropic filtering** | Sharper surfaces at an angle, for a little more work. | Auto, 2×, 4×, 8×, 16× | Auto | at once |
| **Texture sharpness** | Sharp: the detail the game asks for. Soft: one level less, for less shimmer on fine patterns. Off: blurrier; without upscaling, the same as Soft. | Off, Soft, Sharp | Sharp | at once |
| **Shadow quality** | Sets **Sun shadow quality** and **Local shadow quality** together. Mixed when they differ. | Low, Medium, High, Ultra | the game's | short pause |
| **Draw distance** | Lower: less detail far away, less processor load. Above 100%: more of both. | 50% to 200% | 100% | at once |
| **Crowd density** | Pedestrians. Lower: less processor load in the city. | 20% to 100% | 100% | at once |
| **Traffic density** | Moving and parked vehicles. Lower: less processor load in the city. | 20% to 100% | 100% | at once |
| **Free-roam rain** | Rain falls again outside missions when the weather is wet. Missions and cutscenes keep their own. | Off, On | On | at once |

## Advanced upscaling

The defaults suit nearly every card. DLSS 5 is yours to try, and so is the lighter DLSS on RTX 20 and 30.

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **DLSS model** | Shown with DLSS. Default: K on RTX 20 and 30; on RTX 40 and 50, K in DLAA, Quality and Balanced, M in Performance, L in Ultra performance. Recommended: that table on every card. | Default, Recommended, J, K, L, M | Default | next launch |
| **Lighter DLSS** | RTX 20 and 30, shown with DLSS, unofficial. Computes Ray Reconstruction (model F) and DLSS models L and M in INT8, which suits these cards better. Precision stays closest to NVIDIA's image; Performance simplifies more. The file comes with Indica. No effect without Ray Reconstruction or DLSS model L or M. Turning it on takes effect at the next launch. | Off, Precision, Performance | Off | at once |
| **Render size on a 16-pixel grid** | Rounds scaled render sizes to whole 16-pixel tiles. Off keeps the exact size. | Off, On | On | next launch |
| **DLSS 5** | Experimental, RTX 40 and 50. Neural rendering on the final image, before frame generation. Auto lowers its resolution when the GPU cannot keep up, never below 50%. Its file comes with Indica: nothing to download. Unofficial on RTX 40: NVIDIA does not offer it on these cards yet, and turning it on takes effect at the next launch. | Off, Auto, On | Off | at once |

While **DLSS 5** is on Auto or On, its own rows follow:

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **DLSS 5 resolution** | The resolution DLSS 5 works at. It sets most of the GPU cost: 50% is a quarter of the pixels. With Auto, the highest it uses. | 25, 50, 75, 100% | 100% | at once |
| **DLSS 5 passes** | How many times the model processes each frame. Every pass costs about as much as the first. A card with 8 GB runs one. | 1, 2, 3 | 1 | at once |
| **DLSS 5 strength** | How much of the neural image is blended with the game's own. Lower keeps more of the original lighting, at the same GPU cost. | 20, 40, 60, 80, 100% | 100% | at once |
| **DLSS 5 style** | Natural stays closest to the game's own light and shadows. | Natural, Standard, Cinematic | Natural | at once |
| **DLSS 5 local detail** | Its strength on fine structures. | Default, 0 to 200% | Default | at once |
| **DLSS 5 local tone** | Its strength on local brightness and contrast. | Default, 0 to 200% | Default | at once |
| **DLSS 5 faces** | Its strength on the characters' skin, with the automatic mask. | Default, 0 to 200% | Default | at once |
| **DLSS 5 model intensity** | How strongly the model itself reworks the image, before blending. | Default, 0 to 200% | Default, the model's own | at once |
| **DLSS 5 model preset** | Auto leaves the choice to the model. B should be the lighter one: compare the GPU time. | Auto, A, B | Auto | at once |
| **DLSS 5 automatic mask** | Lets the model find faces and skin by itself. | Off, On | On | at once |

## Advanced frame generation

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Pause in game menus** | Stops frame generation while one of the game's menus is open. | Off, On | On | next launch |
| **Frame Warp** | Experimental. Shown while **Upscaling** is on. Makes the camera more responsive: each frame is rotated to your latest movement just before it is displayed. Works in first-person view only; paused in third person. On RTX 20 and 30 and Intel Arc cards, frame generation then uses FSR, at ×2. | Off, On | Off | at once |
| **Maximum rotation** | Shown with **Frame Warp**. Higher keeps up with faster turns, but the edges show more. | 1°, 1.5°, 1.9°, 2.5°, 3°, 4° | 1.9° | at once |
| **Edges** | Shown with **Frame Warp**. What fills the gap a rotation leaves at the edges of the screen. | Mirror, Stretched | Mirror | at once |
| **Unlock multiple frame generation** | Unofficial, RTX 40. DLSS from ×3 to ×6, without Dynamic. While it is on, MFG Unlocker is loaded at every launch, with frame generation off or at ×2 too; while it is off, it is never loaded and DLSS stops at ×2. | Off, On | On | next launch |
| **DLSS frame generation** | Unofficial, RTX 20 and 30. DLSS up to ×4; the files come with Indica. While it is on, FSR does not generate frames. Turns itself off if a game does not start with it. | Off, On | On | next launch |
| **MFG Unlocker version** | Unofficial, RTX 20 to 50. MFG Unlocker, by dashdogy, gives RTX 20, 30 and 40 cards more DLSS frames. Auto uses 1.7.3 on RTX 40 and 1.8.1 on RTX 20 and 30; try the other if frame generation gives you trouble. A version that fails two launches in a row goes back to Auto by itself. **Choose the file…** in the launcher takes a DLL of your own, on any of these cards; Your file then joins the choices. Indica does not check it, and goes back to Auto the first time the game crashes with it. RTX 50 cards generate several frames by themselves: there, Auto loads nothing, and Your file is the only other choice. | Auto, 1.7.3, 1.8.1, Your file | Auto | next launch |
| **XeSS FG ×3 and ×4** | Unofficial and experimental, for NVIDIA and AMD cards. Shown while **Frame generator** is XeSS. XeSS then adds up to three frames between two of the game's, instead of one. If Indica does not know the version of XeSS, it stays at ×2. | Off, On | Off | next launch |

> [!NOTE]
> An unofficial row may stop working after a graphics driver update.

## Advanced ray tracing

The five rows **Ray tracing quality** sets together, each at the game's value by default:

| Setting | Choices | Applies |
| --- | --- | --- |
| **Ray-tracing structure quality**, **Ray-traced sun shadows**, **Ray-traced local shadows** | Low, Medium, High, Ultra | next launch |
| **Ray-traced distant lights**, **Ray-traced moving shadows** | Off, On | next launch |

Two of them have a ceiling, whatever you choose: Indica keeps **Ray-traced sun shadows** on Low, and **Ray-traced local shadows** no higher than the game's own value.

Then, while **Ray tracing** is on:

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Reflection quality** | How many of the reflection rays are traced. Low: one in four. Medium: more on what is seen at a grazing angle. High: all, except on what faces you. Ultra: all. The game's own is High when **Global illumination quality** is High, and Medium otherwise. Held at Ultra by **Ray Reconstruction reflections** on Sharp. | Low, Medium, High, Ultra | Game's | at once |
| **Ray Reconstruction shadows** | Shown with DLSS. While **DLSS Ray Reconstruction** is on, it cleans up the sun's shadows, or the sun's and the lamps', in place of the game's filter. | Game's, Sun, Sun and lamps | Game's | next launch |
| **Ray Reconstruction reflections** | Shown on NVIDIA cards. What **DLSS Ray Reconstruction** gets for reflections; see [below](#ray-reconstruction-reflections). Greyed without ray tracing, without DLSS as the upscaler, and while **DLSS Ray Reconstruction** is off. | Game's, Strip, Raw, Sharp | Game's | next launch |
| **Reflection grain filter** | Shown on NVIDIA cards while **Ray Reconstruction reflections** is at Sharp. For dull surfaces: much less grain on floors, a little less on the underside of an awning, for softer reflections there, with less fine detail; see [below](#ray-reconstruction-reflections). | Off, On | Off | at once |
| **Delay after loading** | Auto: on AMD cards, ray tracing waits about a second after a loading screen. | Off, Auto | Auto | next launch |
| **RT denoiser tuning** | Tunes noise removal in ray-traced reflections and lighting. Off keeps the game's own. | Off, Auto, Crisp, Max, Raw | Off | next launch |
| **Ultra global illumination** | Allows global illumination at Ultra. Off caps it at High. | Off, On | Off | next launch |
| **Steadier bounced light** | For shops and other interiors: clothes racks, shelves and hooks flicker much less. In return, a light that changes comes in half a second to a second late, a car or somebody who passes may leave a faint shade for a moment, and the graphics card takes about 0.4 ms more per frame; see [below](#steadier-bounced-light). | Off, On | Off | next launch |
| **Full-resolution reflections** | Traces reflections at the full render resolution; the game traces them at half. Sharper, for four times the work: lower FPS. | Off, On | Off | next launch |

### Ray Reconstruction reflections

The game traces reflections at half the render resolution, then smooths them with its own filters. Ray Reconstruction is made to do that work itself, and does it better on what has not been filtered yet.

- **Game's**: it gets the reflections as the game filtered them.
- **Strip** and **Raw**: the game's filters are lightened, or left out, on solid surfaces. Glass and water keep them.
- **Sharp**: it gets a ray for every pixel, unfiltered, on solid surfaces, glass and water. Reflections are sharper, water above all: what stands on the shore keeps its shape in the ripples.

Sharp costs about 0.3 ms per frame and 72 MB of video memory, as measured on a GeForce RTX 4090 in 1440p with DLSS Quality.

While it is chosen, **Reflection quality** is held at Ultra, and **Full-resolution reflections** and **Full-resolution water reflections** are greyed, since it already does what they do. Your own choices are kept, and come back with another value. Screen-space reflections no longer cover the ground: its own rays show there.

Sharp needs Ray Reconstruction. In the frames where it does not run, after a cut for example, the game's own filters are back by themselves, so that the bare rays do not stay on the screen. If Ray Reconstruction was off when the game started, F10 says that Sharp is not active this session: restart the game.

**Reflection grain filter** is for what Sharp leaves on dull surfaces. Where a surface spreads what it reflects, a single ray per pixel makes grain, on a wooden floor for example. With the filter, each point of such a surface gets the average of the rays around it, in two steps, as wide as the surface itself spreads them, twelve rendered pixels away at most, and never across the edge of another surface. Mirrors, and the places where things touch the floor, do not change.

- What it gives: 60 to 73 % less grain, and 58 to 69 % less with **Indica Flow**, as filmed at rest on two floors. They still have two to three times the grain that the game's own filters leave, and three to four times with Indica Flow. On the underside of an awning by day it is 18 % less, filmed without Indica Flow.
- What remains: small white dots where a floor is worn, and broad, faint blotches, weaker than without the filter.
- What it takes: reflections on those surfaces are softer and lose some fine detail: the bright lines along the joints of a floor in a glare get fainter.
- What it costs: about 0.2 ms per frame and 6 MB of video memory, as measured on a GeForce RTX 4090 in 1440p with DLSS Quality.

`COROQ_RR_BEER_AVERAGE=1` turns the filter on and `COROQ_RR_BEER_AVERAGE=0` turns it off, whatever the setting says; the row then says so.

`COROQ_RR_BEER=1` turns Sharp on and `COROQ_RR_BEER=0` turns it off, whatever the setting says; the row then says so, and the log names the one that decided. The method is known elsewhere as Beer's Ray Reconstruction: it comes from Beer, with the work of Bionov and luoshengjin (the `NOTICE` file names the projects it came through).

### Steadier bounced light

In a shop, the light that the rays bring onto a clothes rack, a shelf or a hook changes from one frame to the next, and the picture flickers. This choice keeps that light longer, on dark metal too, where the game keeps almost none of it. It needs neither Ray Reconstruction nor **Ray Reconstruction reflections** on Sharp. No preset turns it on.

- What it gives: in the surf shop, at 8 in the morning, the light of a clothes rack swings by 2.6 to 3.9 % with it, and by 14.0 to 15.4 % without. From one frame to the next, that is 0.5 to 1.4 % against 11.1 to 12.5 %. Measured with the camera still, on a GeForce RTX 4090 in 1440p with DLSS Quality and Sharp.
- What it takes: a light that changes comes in a little late. When a light doubles, three quarters of the change take 46 to 48 frames on a wall, about 0.8 seconds at 60 FPS, against 20 or 21 without it, and 39 to 46 frames on dark metal, against 2 at most. A light that becomes eight times stronger shows in 2 or 3 frames. These figures come from made-up scenes. In the game, when day turned to night at once, three quarters of the change of the shop's light took 0.6 seconds and nine tenths 0.95, against 0.04 and 0.18 without it; when the day came back, 0.3 and 0.5, against 0.04.
- What it leaves behind: in a street, 0.3 to 0.6 seconds after a car or somebody has passed, a faint shade of 4.3 % of the light on average, against 1.0 % without it. In the three stretches that were read, it went from 2.0 to 6.7 %.
- What it costs: about 0.4 milliseconds per frame. The program itself takes 0.39 milliseconds against 0.14, in the shop; in the city by day, the whole frame took 13.33 against 12.91 on the graphics card, one run each.
- What has hardly been tried: a moving camera. No trail was seen in a few pictures of a drive by night. Other cards have not been tried.
- In another project, a setting of the same family made far trees flicker for one player; with ours, the trees of one street did not flicker, in fair weather, at noon and in the late afternoon, on an RTX 4090.

After the graphics card was lost and the game restarted, it stays off for that session, and the log says so. `COROQ_GI_HOLD=1` turns it on and `COROQ_GI_HOLD=0` turns it off, whatever the setting says; the row then says so. The rule comes from Beer by Foxhound 0.15.5 (the `NOTICE` file names it), with changes of our own.

## The game's own settings

The next folds hold the game's own settings. What each one changes on PC is not verified. The default is always the game's value, as on the console; Delete, or Y on the controller, goes back to it.

Where a row goes from Low to Ultra, its choices are Low, Medium, High and Ultra.

### Shadows

| Setting | Choices | Applies |
| --- | --- | --- |
| **Sun shadow quality**, **Local shadow quality** | Low to Ultra | short pause |
| **Sun screen-space shadows** | Off, Low, Medium, High. Small shadows where things touch. Low: half as long. High: longer on people | at once |
| **See-through shadow quality** | Low to Ultra | next launch |
| **Tinted see-through shadows** | Off, On | at once |
| **Grass shadows** | Low to Ultra. Medium, High and Ultra give the same picture | at once |
| **Long shadows**, **Particle shadows** | Off, On | at once |
| **Soft shadows** | Low to Ultra | short pause |
| **Distant sun shadows** | Off, Medium, High. Needs ray tracing. Sun shadows cast by anything more than 150 m away. High: up to four times as many rays | at once |

### Lighting and atmosphere

| Setting | Choices | Applies |
| --- | --- | --- |
| **Lighting quality** | Low to Ultra. Medium, High and Ultra give the same picture | next launch |
| **Ambient lighting quality**, **Particle lighting quality**, **Global illumination quality** | Low to Ultra | next launch |
| **Volumetrics quality**: sets fog precision and volumetric lighting together | Low to Ultra | next launch |
| **Fog precision**, **Volumetric lighting quality** | Low to Ultra | next launch |
| **Volumetric full resolution** | Off, On | short pause |
| **Time-of-day quality** | Low to Ultra | at once |
| **Subsurface scattering** | Low to Ultra. How softly light spreads through skin. Low: only up close. High: finer. Ultra: from farther away too | next launch |
| **Light through thin surfaces** | Low to Ultra | at once |
| **Ambient occlusion (SSAO)** | Low, Medium, High. Soft shading in corners and creases. Low: without surface detail. High: every pixel, not one in two | at once |
| **Lens flare resolution shift** | 0 to 4; each step halves their resolution | next launch |

### Textures and streaming

| Setting | Choices | Applies |
| --- | --- | --- |
| **Texture streaming quality** | Low to Ultra | at once |
| **Texture upgrades a frame** | 1, 2, 5, 10, 20, 40 | at once |
| **Decoration texture resolution** | 0 to 3. 0 keeps tattoos and decals at full resolution; each step halves it, down to 1/8 | short pause |
| **People texture limit**, **Vehicle texture limit**, **Weapon texture limit** | Low to Ultra | at once |
| **People props texture limit** | Low to Ultra | next launch |
| **Texture distance, all** | 0.25 to 4 | at once |

Inside this fold, **Texture distance by category** sets the same distance for one kind of thing at a time, at once:

| Setting | Choices |
| --- | --- |
| **Texture distance, high mat.** | 0.0625 to 1 |
| **Texture distance, medium mat.** | 0.125 to 2 |
| **Texture distance, low mat.**, **Texture distance, buildings**, **Texture distance, objects**, **Texture distance, HD models**, **Texture distance, lone HD** | 0.25 to 4 |
| **Texture distance, distant** | 0.5 to 8 |
| **Texture distance, far 1** | 1 to 16 |
| **Texture distance, far 2** | 2 to 32 |
| **Texture distance, far 3** | 4 to 64 |
| **Texture distance, far 4** | 8 to 128 |

### Detail and distance

| Setting | Choices | Applies |
| --- | --- | --- |
| **Object detail distance** | 0.25 to 4 | at once |
| **Grass detail distance** | 50% to 200% | at once |
| **Small object cull size** | 0 to 4; higher leaves out more small objects | at once |
| **Tessellation** | Low to Ultra | next launch |
| **Imposter quality**, **Decal quality**, **Surface relief** | Low to Ultra | at once |
| **Deep surface quality** | Low to Ultra | short pause |
| **Vehicle detail bias** | -1 to 1 | at once |
| **High-detail vehicles** | 0 to 8 | next launch |
| **Damage models** | Off, On | at once |
| **Particle quality** | Low to Ultra. High and Ultra give the same picture | next launch |

### Water and reflections

| Setting | Choices | Applies |
| --- | --- | --- |
| **Water quality**: sets water simulation, waves and water tessellation together | Low to Ultra | next launch |
| **Water simulation quality**, **Water wave simulation**, **Water tessellation** | Low to Ultra | next launch |
| **Water lighting** | Low, Medium, High. Light seen inside the water. Low: a quarter of the render resolution. Medium: half. High: full resolution | short pause |
| **Full-resolution water reflections** | Off, On. Sharper, but four times the rays on water: fewer FPS. Off: half the render resolution. Greyed without ray tracing, and when **Full-resolution reflections** is on or **Ray Reconstruction reflections** on Sharp, which already do it | next launch |
| **Water screen-space reflection** | Off, On; greyed without ray tracing | at once |
| **Mirror quality** | Low to Ultra | next launch |

### Vegetation and hair

| Setting | Choices | Applies |
| --- | --- | --- |
| **Tree quality** | Low to Ultra | at once |
| **Tree distance** | 100, 150, 200, 300, 400%. Indica's own and experimental: how far trees and bushes keep their full detail. 100% is the game's own distance; higher costs more | next launch |
| **Tree tessellation** | Off, On | at once |
| **Fur display quality**, **Hair simulation quality** | Low to Ultra | at once |
| **Hair memory budget** | Low to Ultra | next launch |

### Engine features

| Setting | Choices | Applies |
| --- | --- | --- |
| **Asynchronous compute** | Off, On | next launch |
| **Variable-rate shading** | Off, On. Computes nearly all the scenery at half its definition: a slightly less sharp picture. Little or no gain, depending on the card. Greyed on a card that cannot do it (GeForce before the RTX 20 and GTX 16, Radeon before the RX 6000) | next launch |
| **Transfer queues** | Off, On | next launch |
| **Map multisampling** | Greyed: the game never reads this setting, and it changes nothing yet | |

## Frame pacing

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Sync interval** | Only used when the game's frame rate is 0. | 1, 2, 3, 4 | the game's | short pause |
| **Background FPS limit** | While the game's window is not in front. | Off, 30 FPS, 60 FPS | Off | at once |
| **FPS limit for VRR** | Caps FPS just below the screen's refresh rate, as G-SYNC and FreeSync need: 138 FPS at 144 Hz. A lower **Frame rate limit** still applies. | Off, On | Off | at once |

## Memory

This fold is tagged **For support**: leave it alone unless support asks.

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **VRAM limit** | The game sees a card with this much VRAM. It can be given less than this limit. | Auto, or 4 GB up to the size of your card | Auto | next launch |
| **Shared surface memory** | Makes render surfaces share their video memory. Usually takes more of it and can leave [orange dots at night](troubleshooting.md#orange-dots-at-night). Leave it on Auto, which does not share it. | Off, On, Auto | Auto | next launch |
| **Texture budget** | Adaptive: lowered only while a card under 10 GB runs short of VRAM. Auto: lowered from the start on those cards. Reduced: a third of VRAM on every card, with less detailed textures. | Adaptive, Reduced, Auto | Adaptive | next launch |

If the card fills up, start with **Texture detail**: see [The graphics card fills up](troubleshooting.md#the-graphics-card-fills-up).

## Other game settings

A setting of the game that no other row names lands in this last fold. It is there only when there is one.
