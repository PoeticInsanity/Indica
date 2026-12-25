# Graphics

`Docs / In-game menu (F10) / Graphics`

What to change for higher FPS, for a sharper image, or when VRAM runs low.

**On this page:** [Upscaling](#upscaling) · [Frame rate and latency](#frame-rate-and-latency) · [Lighting](#lighting) · [Detail](#detail) · [Advanced upscaling](#advanced-upscaling) · [Advanced frame generation](#advanced-frame-generation) · [Advanced ray tracing](#advanced-ray-tracing) · [The game's own settings](#the-game-s-own-settings) · [Frame pacing](#frame-pacing) · [Memory](#memory) · [Other game settings](#other-game-settings)

To the right of the title, two resolutions: the one the game renders at, then the one sent to the screen, for example 1707 × 960 → 2560 × 1440.

Upscaling, frame rate, light and detail stand on the page. Everything after them is in folds.

## Upscaling

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Upscaling** | Renders at a lower resolution, then upscales: higher FPS. Off: the game does its own upscaling, from its render scale; on Series S, FSR does it in the console's place. Only what this card supports is listed; on an RTX card, the help says why DLSS is missing. | Off, DLSS, FSR, XeSS | DLSS where the card has it, XeSS on Intel Arc, else FSR | short pause |
| **FSR version** | Shown with FSR. Auto: FSR 4 on Radeon RX 9000, FSR 3.1 on other cards. FSR 4 is sharper but costs more FPS, FSR 4 Light costs less. GeForce and Arc cards have FSR 4 Light only. The help names the version recommended for the card. A version the card cannot run is grayed out. On cards other than the Radeon RX 9000, the game uses FSR 3.1 while FSR 4's shaders are being prepared. If the driver refuses FSR 4, the game uses FSR 3.1 until you close it. | Auto, FSR 4, FSR 4 Light, FSR 3.1 | Auto | next launch |
| **Upscaling mode** | Sets the render resolution. Lower: higher FPS, softer image. DLAA is named Native AA without DLSS. A mode that breaks the image at this resolution is grayed out. | Ultra performance, Performance, Balanced, Quality, Ultra quality, DLAA (native), Custom | The one advised for the card | short pause |
| **Internal resolution** | Percentage of the output resolution, on each side. Shown with **Ultra quality** and **Custom**. | 33% to 100% | 75% | short pause |
| **Sharpening** | Sharpens the upscaled image. With DLSS: NIS or CAS, CAS being gentler on hard edges, with fewer halos. With FSR: RCAS or NIS; changing between the two waits for the next launch. With XeSS: NIS. | Off, then 1 to 10 for each filter | Off | at once |
| **Render scale (game's)** | The game's own scaling. Shown while **Upscaling** is off. | 1/2 to 1/1 | the game's | short pause |
| **Temporal anti-aliasing** | The game's own smoothing; 0 turns it off. Shown while **Upscaling** is off: DLSS, FSR and XeSS bring theirs. | 0, 1, 2 | 1, as on the console | short pause |

## Frame rate and latency

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Frame rate limit** | The most frames shown per second, generated ones included. The game sets 30 FPS, as on the console. | Set by the game, 20, 30, 40, 60, 75, 90, 120, 144 FPS, Unlocked | Unlocked | at once |
| **Limit applies to** | What the limit counts while frames are generated. Displayed FPS: generated frames stay under it. Rendered FPS: it sets the base rate and generation adds frames on top. | Displayed FPS, Rendered FPS | Displayed FPS | at once |
| **Frame generation** | Adds frames between those the game renders. Keeps low latency on: Reflex on a GeForce card, Indica's own on the others. Dynamic follows the screen's refresh rate. | Off, ×2, ×3, ×4, ×5, ×6, ×8, Dynamic | Off | short pause |
| **Frame generator** | What makes those frames. Shown when this card has the choice. | DLSS, FSR, XeSS | DLSS where the card makes it, XeSS on Intel Arc, else FSR | short pause; to or from XeSS, next launch |
| **Automatic generation** | Suspends generation when the game drops below 30 FPS and resumes at 40, if video memory allows. | Off, On | Off | at once |
| **NVIDIA Reflex**, **AMD Anti-Lag 2** or **Intel XeLL** | Reduces input lag. The row is the one your card has. While XeSS generates frames, Intel XeLL does the work on every card; while FSR does, or DLSS on RTX 40 and 50, Indica's own low latency works, even when the row is off, unless Anti-Lag 2 or XeLL is at work. It was measured on a GeForce card alone so far: there is no figure for AMD or Intel. On a GeForce card, Indica's own low latency also replaces Reflex's wait when no frames are generated, and costs fewer FPS; Reflex takes over when a frame rate limit or the display caps the FPS. Boost keeps GPU clocks high in both cases. | Off, On, Boost | On with Reflex, Off with the other two | at once; turning on Anti-Lag 2 or XeLL the first time waits for the next launch |

What each card can add (the two rows named here are in [Advanced frame generation](#advanced-frame-generation)):

| Card | Frame generation |
| --- | --- |
| RTX 50 | DLSS from ×2 to the most its driver allows, and Dynamic |
| RTX 40 | DLSS ×2, then ×3 to ×6 with **Unlock multiple frame generation** |
| RTX 20 and 30 | DLSS up to ×4 with **DLSS frame generation** |
| Intel Arc | XeSS from ×2 to ×4, as far as its driver allows |
| Any card | FSR ×2, and XeSS ×2 |

- Expect more latency and artifacts when the game renders under 40 FPS before generation, at ×6 or more on an RTX 20, 30 or 40, and on a card with 8 GB of VRAM or less. The menu warns you when one of these applies.
- With **Upscaling** off, DLSS frame generation makes the game render at the resolution of DLSS Quality.
- On a Radeon RX 9000, the AMD driver (26.10.1 or later) can handle FSR's frame pacing itself, when the game starts with frame generation on and **Frame Warp** off: in full screen, with a variable refresh rate (VRR) and **Allow tearing** on. The driver decides, and does not show whether it does.

## Lighting

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Ray tracing** | Off lowers the GPU load: sun shadows then use the game's shadow maps, and interiors lose their indirect lighting. Locked on a card without DXR 1.1. | Off, On | On | next launch |
| **Ray tracing quality** | Sets the first six rows of [Advanced ray tracing](#advanced-ray-tracing) together. Mixed when they differ. | Low, Medium, High, Ultra | the game's | next launch |
| **DLSS Ray Reconstruction** | Less grain in ray-traced shadows and lighting, at a cost in frame rate. NVIDIA RTX, with DLSS. Locked without ray tracing. | Off, On | Off | at once |
| **AMD FSR Ray Regeneration** | Replaces the row above on Radeon RX 9000, with FSR. Experimental: watch for blur or ghosting in shadows and reflections. Locked without ray tracing. | Off, On | Off | at once |
| **Fallback lighting without RT** | A uniform light indoors, and outdoors where the game's own indirect light is darker. Off keeps only the game's own. Shown without ray tracing. | Off, On | On | next launch |

## Detail

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Texture detail** | Each level down frees video memory at once. | Full, 1 level down, 2 levels down | Full | at once |
| **Anisotropic filtering** | Sharper surfaces at an angle, for a little more work. | Auto, 2×, 4×, 8×, 16× | Auto | at once |
| **Texture sharpness** | Sharp: the detail the game asks for. Soft: one level less, for less shimmer on fine patterns. Off: blurrier; without upscaling, the same as Soft. | Off, Soft, Sharp | Sharp | at once |
| **Shadow quality** | Sets **Sun shadow quality** and **Local shadow quality** together. Mixed when they differ. | Low, Medium, High, Ultra | the game's | short pause |
| **Draw distance** | Lower: less detail far away, less processor load. Above 100%: more of both. | 50% to 200% | 100% | at once |
| **Crowd density** | Pedestrians. Lower: less processor load in the city. | 20% to 100% | 100% | at once |
| **Traffic density** | Moving and parked vehicles. Lower: less processor load in the city. | 20% to 100% | 100% | at once |
| **Free-roam rain** | Rain falls again outside missions when the weather is wet. Missions and cutscenes keep their own. | Off, On | On | at once |

## Advanced upscaling

The defaults of the first two rows suit nearly every card. DLSS 5 is yours to try.

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **DLSS model** | Shown with DLSS. Default: K on RTX 20 and 30; on RTX 40 and 50, K in DLAA, Quality and Balanced, M in Performance, L in Ultra performance. Recommended: that table on every card. | Default, Recommended, J, K, L, M | Default | next launch |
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
| **Frame Warp** | Experimental. Shown while **Upscaling** is on. Makes the camera more responsive: each frame is rotated to your latest movement just before it is displayed. On RTX 20 and 30 and Intel Arc cards, frame generation then uses FSR, at ×2. | Off, On | Off | at once |
| **Maximum rotation** | Shown with **Frame Warp**. Higher keeps up with faster turns, but the edges show more. | 1°, 1.5°, 1.9°, 2.5°, 3°, 4° | 1.9° | at once |
| **Edges** | Shown with **Frame Warp**. What fills the gap a rotation leaves at the edges of the screen. | Mirror, Stretched | Mirror | at once |
| **Unlock multiple frame generation** | Unofficial, RTX 40. DLSS from ×3 to ×6, without Dynamic. | Off, On | On | next launch |
| **DLSS frame generation** | Unofficial, RTX 20 and 30. DLSS up to ×4; the files come with Indica. While it is on, FSR does not generate frames. Turns itself off if a game does not start with it. | Off, On | On | next launch |

> [!NOTE]
> An unofficial row may stop working after a graphics driver update.

## Advanced ray tracing

The six rows **Ray tracing quality** sets together, each at the game's value by default:

| Setting | Choices | Applies |
| --- | --- | --- |
| **Reflection quality**, **Ray-tracing structure quality**, **Ray-traced sun shadows**, **Ray-traced local shadows** | Low, Medium, High, Ultra | next launch |
| **Ray-traced distant lights**, **Ray-traced moving shadows** | Off, On | next launch |

Two of them have a ceiling, whatever you choose: Indica keeps **Ray-traced sun shadows** on Low, and **Ray-traced local shadows** no higher than the game's own value.

Then, while **Ray tracing** is on:

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Ray Reconstruction shadows** | Shown with DLSS. While **DLSS Ray Reconstruction** is on, it cleans up the sun's shadows, or the sun's and the lamps', in place of the game's filter. | Game's, Sun, Sun and lamps | Game's | next launch |
| **Delay after loading** | Auto: on AMD cards, ray tracing waits about a second after a loading screen. | Off, Auto | Auto | next launch |
| **RT denoiser tuning** | Tunes noise removal in ray-traced reflections and lighting. Off keeps the game's own. | Off, Auto, Crisp, Max, Raw | Off | next launch |
| **Ultra global illumination** | Allows global illumination at Ultra. Off caps it at High. | Off, On | Off | next launch |
| **Full-resolution reflections** | Traces reflections at the full render resolution; the game traces them at half. Sharper, for four times the work: lower FPS. | Off, On | Off | next launch |

## The game's own settings

The next folds hold the game's own settings. What each one changes on PC is not verified. The default is always the game's value, as on the console; Delete, or Y on the controller, goes back to it.

Where a row goes from Low to Ultra, its choices are Low, Medium, High and Ultra.

### Shadows

| Setting | Choices | Applies |
| --- | --- | --- |
| **Sun shadow quality**, **Local shadow quality** | Low to Ultra | short pause |
| **Sun screen-space shadows** | 0 to 3 | at once |
| **See-through shadow quality** | Low to Ultra | at once |
| **Tinted see-through shadows** | Off, On | at once |
| **Grass shadows** | Low to Ultra | at once |
| **Long shadows**, **Particle shadows** | Off, On | at once |
| **Soft shadows** | Low to Ultra | short pause |
| **Height-map shadow quality** | 0 to 3 | at once |

### Lighting and atmosphere

| Setting | Choices | Applies |
| --- | --- | --- |
| **Lighting quality**, **Global illumination quality**, **Volumetrics quality**, **Volumetric lighting quality** | Low to Ultra | next launch |
| **Volumetric full resolution** | Off, On | short pause |
| **Time-of-day quality** | Low to Ultra | at once |
| **Subsurface scattering** | Low to Ultra | next launch |
| **Light through thin surfaces** | Low to Ultra | at once |
| **Screen-space samples** | 1, 2, 4, 8 | at once |
| **Lens flare resolution shift** | 0 to 4; each step halves their resolution | at once |

### Textures and streaming

| Setting | Choices | Applies |
| --- | --- | --- |
| **Texture streaming quality** | Low to Ultra | at once |
| **Texture upgrades a frame** | 1, 2, 5, 10, 20, 40 | at once |
| **Decoration texture resolution** | 0 to 3. 0 keeps tattoos and decals at full resolution; each step halves it, down to 1/8 | short pause |
| **People texture limit**, **People props texture limit**, **Vehicle texture limit**, **Weapon texture limit** | Low to Ultra | at once |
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
| **Object detail distance**, **Grass detail distance** | 0.25 to 4 | at once |
| **Small object cull size** | 0 to 4; higher leaves out more small objects | at once |
| **Tessellation** | Low to Ultra | next launch |
| **Parallax occlusion quality**, **Imposter quality**, **Decal quality** | Low to Ultra | at once |
| **Deep surface quality** | Low to Ultra | short pause |
| **Vehicle detail bias** | -1 to 1 | at once |
| **High-detail vehicles** | 0 to 8 | at once |
| **Damage models** | Off, On | at once |
| **Particle quality** | Low to Ultra | next launch |

### Water and reflections

| Setting | Choices | Applies |
| --- | --- | --- |
| **Water quality**, **Water lighting quality**, **Water simulation quality**, **Water wave simulation**, **Water tessellation** | Low to Ultra | next launch |
| **Water reflection width** | 256 to 2048 | at once |
| **Water reflection height** | 128 to 1024 | at once |
| **Water screen-space reflection** | Off, On | at once |
| **Mirror quality** | Low to Ultra | next launch |

### Vegetation and hair

| Setting | Choices | Applies |
| --- | --- | --- |
| **Tree quality** | Low to Ultra | at once |
| **Tree distance** | 100, 150, 200, 300, 400%. Indica's own and experimental: how far trees and bushes keep their full detail. 100% is the game's own distance; higher costs more | next launch |
| **Tree tessellation** | Off, On | at once |
| **Fur display quality**, **Hair memory budget**, **Hair simulation quality** | Low to Ultra | at once |

### Engine features

| Setting | Choices | Applies |
| --- | --- | --- |
| **Asynchronous compute**, **Transfer queues**, **Variable-rate shading**, **Map multisampling** | Off, On | at once |

## Frame pacing

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **Sync interval** | Only used when the game's frame rate is 0. | 1, 2, 3, 4 | the game's | short pause |
| **Background FPS limit** | While the game's window is not in front. | Off, 30 FPS, 60 FPS | Off | at once |
| **FPS limit for VRR** | Caps FPS just below the screen's refresh rate, as G-SYNC and FreeSync need: 138 FPS at 144 Hz. Replaces **Frame rate limit**. | Off, On | Off | at once |

## Memory

This fold is tagged **For support**: leave it alone unless support asks.

| Setting | What it does | Choices | Default | Applies |
| --- | --- | --- | --- | --- |
| **VRAM limit** | The game sees a card with this much VRAM. It can be given less than this limit. | Auto, or 4 GB up to the size of your card | Auto | next launch |
| **Shared surface memory** | Saves video memory by letting render surfaces share it; can leave [orange dots at night](troubleshooting.md#orange-dots-at-night). Not needed with 16 GB or more. | Off, On, Auto | Auto | next launch |
| **Texture budget** | Adaptive: lowered only while a card under 10 GB runs short of VRAM. Auto: lowered from the start on those cards. Reduced: a third of VRAM on every card, with less detailed textures. | Adaptive, Reduced, Auto | Adaptive | next launch |

If the card fills up, start with **Texture detail**: see [The graphics card fills up](troubleshooting.md#the-graphics-card-fills-up).

## Other game settings

A setting of the game that no other row names lands in this last fold. It is there only when there is one.
