# Indica settings files

`Docs / Launcher / Settings files`

Where a game's settings files are, how the launcher and the in-game menu share them, and what each key of `graphics.json` means.

**On this page:** [In short](#in-short) · [Launcher appearance and accessibility](#launcher-appearance-and-accessibility) · [Settings backups and restore](#settings-backups-and-restore) · [Where the files are](#where-the-files-are) · [Portable mode](#portable-mode) · [One file for the launcher and F10](#one-file-for-the-launcher-and-f10) · [Share or compare settings](#share-or-compare-settings) · [Keys of `graphics.json`](#keys-of-graphics-json)

For players. French version: `settings.fr.md`.

## In short

- Each game keeps its settings in its own folder. The launcher's **Game settings** and the in-game menu (F10) are one menu, with the same pages, names and values: they read and write the same files, so a change made in one shows in the other.
- To compare two setups, or to move one to another PC, export a preset and import it there.
- Indica never changes the game's own files.

## Launcher appearance and accessibility

**Settings › General** holds the launcher's own display and accessibility choices; they do not change a game's graphics settings:

| Setting | Choices | What it does |
| --- | --- | --- |
| **Display language** | System and the available languages | Changes the launcher and the in-game menu (F10) language. |
| **Theme** | **System**, **Dark**, **Light** | Follows Windows or keeps the launcher dark or light. |
| **Text size** | **Small**, **Medium**, **Large** | Scales the launcher's text; it is reduced to fit the window when needed. |
| **Reduce transparency** | on or off | Uses solid panels in the launcher and in the game's panels (F9, F10). Turned on by Windows when transparency is off. |
| **Reduce motion** | on or off | Reduces transitions and animation. Turned on by Windows when animation is off. |
| **Expand all sections** | on or off | Opens every fold on launcher settings pages; in F10 it applies from the game's next launch. |

## Settings backups and restore

**Settings › General** › **Settings backups** keeps copies of your launcher settings, keys, presets and add-on choices before changes, plus manual copies you make with **Back up now**. Saves and caches are never included. Choose a backup and **Roll back** to restore it; Indica saves your current settings, keys, presets and add-on choices first so you can go back again. A rollback restores the files in the backup and leaves files added later in place; if it fails partway, it restores the files it already changed.

## Where the files are

| What | Where |
| --- | --- |
| A game's graphics, sound and language | `%APPDATA%\Indica\games\<key>\graphics.json` |
| A game's performance panel and key bindings | `%APPDATA%\Indica\games\<key>\overlay.toml` |
| Saved presets | `%APPDATA%\Indica\presets\<name>.json` |
| The launcher's own files, used as the starting point of a new game | `%APPDATA%\Indica\graphics.json`, `%APPDATA%\Indica\overlay.toml` |

`<key>` is a short code derived from the game's executable name; look for the folder changed last in `%APPDATA%\Indica\games`.

> [!IMPORTANT]
> Both files are plain text: you can open them in any editor, but close the game and the launcher's settings first, or your edit may be overwritten.

## Portable mode

Indica can keep its files in its own folder, to use it from another drive or on another PC: Settings › Shaders and storage › **Portable mode** › **Turn on…**. It copies the settings, saves, shaders, mods and logs of this PC into a folder named `portable`, beside `Indica.exe`, then restarts. The files of this PC stay where they are: delete them yourself if you no longer need them. A script hook kept outside the mods folder is not copied: put it in that folder first.

| In these guides | In portable mode |
| --- | --- |
| `%APPDATA%\Indica` | `portable\Roaming\Indica` |
| `%LOCALAPPDATA%\Indica` | `portable\Local\Indica` |
| `Pictures\Indica` | `portable\Screenshots` |

- **To move it**, close Indica, then copy its whole folder. It finds its files again by itself, and the game too if it is at the same place on Indica's drive. The shaders are prepared again on another PC, and with an NVIDIA card as soon as the folder changes.
- **Turn off…** goes back to the settings and saves of this PC. The folder stays, renamed `portable-off`, and its saves are offered on the game's page, under **Saves**.
- To start with nothing from this PC, make an empty folder named `portable` beside `Indica.exe` yourself, then open Indica.
- Indica must be in a folder of yours, such as `C:\Games\Indica`, not in Program Files. On a USB drive, prefer exFAT or NTFS: FAT32 takes no file above 4 GB.
- Updating, repairing or uninstalling Indica leaves the `portable` folder in place. Versions before 1.6.0 do not know it: they open the files of the PC.
- What Windows and the graphics driver keep stays on each PC: the driver's profile and shader cache, shortcuts, temporary files. So do the screenshots taken before.

## One file for the launcher and F10

The launcher and the in-game menu write the same `graphics.json`. Each one rereads the file before it writes and changes only the keys you changed, so the two never undo each other. A setting marked **Next launch** below is saved at once and used the next time the game starts; during a game, the launcher names what waits for it and offers **Restart the game**.

The launcher's **Game settings > Controls > Key layout** row is a two-segment slider with **Indica** (default) and **Modern**. **Indica** uses the stock **Action game** key and mouse bindings with only these changes: `[keys] Walk = "LAlt"`, `DpadDown = "Down, Z"` (**Z** is a second D-pad Down key for the map and character wheel while the stock Down arrow remains, GTA V muscle memory), `LS = "LShift, CapsLock"` and `RS = "C, CapsLock"` (**Caps Lock** on LS and RS forms the L3 + R3 chord for slow-motion aim and on-foot scan), `[on_foot] walk_scale = 0.4` (adjustable from 20% to 80% in F10), `[keys.vehicle] RB = "Mouse1, Q"` and `[keys.boat] RB = "Mouse1, Q"` (**Q** selects the next station while **Mouse1** remains), and `[mouse] enabled = true`. **Modern** uses the unmodified stock **Action game** defaults. Choosing either applies it at once; the row shows **Custom** when the overlay matches neither layout. There is no Sprint helper, no `[keys] Sprint` binding, no `on_foot.sprint_mode` write, no A, X or B override and no other change. A new installation uses the **Indica** layout as its default without writing an overlay; existing users' overlays are not silently rewritten. Applying a layout writes its key maps in every context (the stock Action defaults for **Modern**, or Action plus the changes above for **Indica**), removes legacy `[keys]` Sprint and Aircraft extras, and leaves prompts and unrelated settings untouched. Saved keybind profile data and customizations are preserved; the per-device profile UI is not shown in this follow-up. F10 can also rebind any key. The legacy VODKA-only RightStickMouse bind is absent and unsupported in 1.5.0 and has been removed from this reference.

## Share or compare settings

1. Open the game's page, then **Game settings**. **Preset** is the first row of **Quick settings**: click it to open the list.
2. Choose **Save these settings as…** to keep the current ones, then click the export icon beside the new preset.
3. Copy the `.json` file to the other PC. There, open the same list and choose **Import…**.

A preset holds the display mode, resolution, frame rate limit and graphics settings of **Quick settings** and **Graphics**; what it does not name goes back to its default. Everything else stays as it is on this PC: monitor, keys, performance panel, sound, language and VRAM limit. The built-in **Series S**, **Series X** and **PS5 Pro** presets also select their Console; your own presets never change the console. To compare 1:1 with another build, export a preset from both and compare the two files in a text editor: each line is one key of the tables below.

The preset in use is ticked in the list. Change a setting it holds and the row says **Custom**, with the preset it comes from and how many settings changed: **Revert** goes back to that preset, **Save** keeps your mix under a name. Right after a pick, **Undo** puts back what was there before. If you pick a preset while the row says **Custom**, those settings stay in the list as **Custom**, *as before*: pick it and they all come back. The icons beside your own presets rename, export and delete them. Each game has its own preset in use, written under the key `preset` of its `graphics.json`; the settings from before it are under `custom`.

An imported file must be an Indica preset of at most 64 KB in plain JSON. A setting given twice, an unknown setting, this PC's monitor, audio device, language or console, or a value the game's settings refuse stops the import before anything is written; replacing a preset of the same name asks first.

## Keys of `graphics.json`

Keys written `group.name` are inside the object `group` (`display`, `audio`). A key that is absent takes its default. **Remembered** means the launcher keeps the value for the upscaler it belongs to.

### Graphics

| Key | Setting | Values | Default | Applied |
| --- | --- | --- | --- | --- |
| `upscaler` | Upscaling | `off`, `dlss`, `fsr`, `xess` | `auto` | Live |
| `fsr_version` | FSR version | `auto`, `4`, `4-light`, `3.1` | `auto` | Next launch |
| `dlss_mode` | Upscaling mode | `dlaa`, `quality`, `balanced`, `performance`, `ultra_performance`, `custom` | The one advised for the card, `quality` without advice | Live |
| `render_scale` | Internal resolution | 33 – 100 | `75` | Live |
| `sharpen` | Sharpening | 0 – 1 (step 0.1) | `0` | Live |
| `sharpen_dlss` | Sharpening | 0 – 1 (step 0.1) or `null` | — | Remembered |
| `sharpen_fsr` | Sharpening | 0 – 1 (step 0.1) or `null` | — | Remembered |
| `sharpen_xess` | Sharpening | 0 – 1 (step 0.1) or `null` | — | Remembered |
| `dlss_sharpener` | Sharpening | `nis`, `cas`, `rcas` | `nis` | Live |
| `fsr_sharpener` | Sharpening | `rcas`, `nis` | `rcas` | Next launch |
| `frame_rate_cap` | Frame rate limit | `0`, `20`, `30`, `40`, `60`, `75`, `80`, `90`, `120`, `144` | `0` | Live |
| `middle_image` | Indica Flow | `auto`, `on`, `off` | `auto` | Live; next launch to turn it on in a game that started without it |
| `middle_image_steps` | Minimum game frames | `24`, `20`, `30`, `35`, `40` | `24` | Live |
| `frame_generation` | Frame generation | `off`, `2x`, `3x`, `4x`, `5x`, `6x`, `8x`, `dynamic` | `off` | Live |
| `frame_generation_multiplier` | Frame generation | `2`, `3`, `4`, `5`, `6`, `8` | `2` | Live |
| `frame_generator` | Frame generator | `dlss`, `fsr`, `xess` | `auto` | Live |
| `frame_generation_auto` | Automatic generation | `true`, `false` or `null` | `false` | Live |
| `frame_rate_cap_frames` | Limit applies to | `displayed`, `rendered` or `null` | `displayed` | Live |
| `reflex` | NVIDIA Reflex | `off`, `on`, `boost` | `on` | Live |
| `anti_lag` | AMD Anti-Lag 2 | `true`, `false` | `true` | Live |
| `vendor_latency` | AMD Anti-Lag 2, Intel XeLL | `true`, `false` | `false` | Next launch |
| `ray_tracing_mode` | Ray tracing | `dxr`, `off` or `null` | `dxr` | Next launch |
| `dlss_rr` | DLSS Ray Reconstruction | `true`, `false` or `null` | `false` | Live |
| `fsr_rr` | AMD FSR Ray Regeneration | `true`, `false` or `null` | `false` | Live |
| `rt_off_light` | Fallback lighting without RT | `uniform`, `off` | `uniform` | Next launch |
| `texture_detail` | Texture detail | `0`, `1`, `2` | `0` | Live |
| `anisotropic_filtering` | Anisotropic filtering | `auto`, `2`, `4`, `8`, `16` | `auto` | Live |
| `texture_sharpness` | Texture sharpness | `off`, `soft`, `sharp` | `sharp` | Live |
| `draw_distance` | Draw distance | `50`, `60`, `70`, `80`, `90`, `100`, `125`, `150`, `175`, `200` or `null` | `100` | Live |
| `crowd_density` | Crowd density | `20`, `30`, `40`, `50`, `60`, `70`, `80`, `90`, `100` or `null` | `100` | Live |
| `traffic_density` | Traffic density | `20`, `30`, `40`, `50`, `60`, `70`, `80`, `90`, `100` or `null` | `100` | Live |
| `rain_fix` | Free-roam rain | `true`, `false` | `true` | Live |
| `dlss_preset` | DLSS model | `default`, `recommended`, `j`, `k`, `l`, `m` | `default` | Next launch |
| `dlss_int8` | Lighter DLSS | `off`, `precision`, `performance` | `off` | Live |
| `render_grid` | Render size on a 16-pixel grid | `on`, `off` | `on` | Next launch |
| `dlss_nr` | DLSS 5 (experimental) | `off`, `auto`, `on` | `off` | Live |
| `dlss_nr_scale` | DLSS 5 resolution | `100`, `75`, `50`, `25` | `100` | Live |
| `dlss_nr_passes` | DLSS 5 passes | `1`, `2`, `3` | `1` | Live |
| `dlss_nr_strength` | DLSS 5 strength | `100`, `80`, `60`, `40`, `20` | `100` | Live |
| `dlss_nr_style` | DLSS 5 style | `1`, `0`, `2` | `1` | Live |
| `dlss_nr_detail` | DLSS 5 local detail | `default`, `0`, `10`, `25`, `50`, `75`, `100`, `150`, `200` | `default` | Live |
| `dlss_nr_tone` | DLSS 5 local tone | `default`, `0`, `10`, `25`, `50`, `75`, `100`, `150`, `200` | `default` | Live |
| `dlss_nr_faces` | DLSS 5 faces | `default`, `0`, `10`, `25`, `50`, `75`, `100`, `150`, `200` | `default` | Live |
| `dlss_nr_intensity` | DLSS 5 model intensity | `default`, `0`, `10`, `25`, `50`, `75`, `100`, `150`, `200` | `default` | Live |
| `dlss_nr_preset` | DLSS 5 model preset | `auto`, `a`, `b` | `auto` | Live |
| `dlss_nr_auto_mask` | DLSS 5 automatic mask | `on`, `off` | `on` | Live |
| `menu_fg_pause` | Pause in game menus | `on`, `off` | `on` | Next launch |
| `frame_warp` | Frame Warp (experimental) | `true`, `false` | `false` | Live |
| `frame_warp_reach` | Maximum rotation | `10`, `15`, `19`, `25`, `30`, `40` | `19` | Live |
| `frame_warp_edges` | Edges | `mirror`, `stretch` | `mirror` | Live |
| `mfg_unlocker` | Unlock multiple frame generation (unofficial) | `true`, `false` or `null`; on RTX 40, `true` loads MFG Unlocker at every start, whatever `frame_generation` says. A `graphics.json` that holds `3x` to `6x` without this key reads as `true`; a preset without it leaves the setting as it is | `false` | Next launch |
| `dlss_fg_rtx2030` | DLSS frame generation (unofficial) | `true`, `false` or `null` | `true` | Next launch |
| `mfg_unlocker_version` | MFG Unlocker version (unofficial) | `auto`, `1.7.3`, `1.8.1`, `own` (your file, chosen in the launcher); on RTX 50, `1.7.3` and `1.8.1` load nothing | `auto` | Next launch |
| `xefg_mfg` | XeSS FG ×3 and ×4 (unofficial) | `true`, `false` or `null` | `false` | Next launch |
| `fg_motion_repair` | Motion repair | `on`, `off` | `on` | Next launch |
| `rr_raw_shadows` | Ray Reconstruction shadows | `off`, `sun`, `both` | `off` | Next launch |
| `rt_hold_frames` | Delay after loading | `auto`, `off` | `auto` | Next launch |
| `rt_tuning` | RT denoiser tuning | `off`, `auto`, `crisp`, `max`, `raw` | `off` | Next launch |
| `gi_ultra` | Ultra global illumination | `off`, `on` | `off` | Next launch |
| `gi_hold` | Steadier bounced light | `off`, `on` | `off` | Next launch |
| `full_reflections` | Full-resolution reflections | `off`, `on` | `off` | Next launch |
| `rr_reflections` | Ray Reconstruction reflections | `title`, `strip`, `raw`, `sharp` | `title` | Next launch |
| `rr_grain_filter` | Reflection grain filter | `off`, `on` | `off` | Live |
| `sun_shadow_full` | Whole sun shadow map | `off`, `on` | `off` | Next launch |
| `rr_model` | Ray Reconstruction model | `auto`, `d`, `e`, `f`, `default` | `auto` | Next launch |
| `rt_compact_prebuilt` | Compact prebuilt structures | `auto`, `on`, `off` | `auto` | Next launch |
| `rt_experimental` | Experimental RT upgrades | `off`, `on` | `off` | Next launch |
| `rt_probes` | Ultra GI probe spacing | `32`, `16`, `8` | `32` | Next launch |
| `hair_shadows` | Hair in sun shadows | `on`, `off` | `on` | Next launch |
| `tree_distance` | Tree distance | `100%`, `150%`, `200%`, `300%`, `400%` | `100%` | Next launch |
| `async_compute_queue` | Asynchronous compute queue | `off`, `on` | `off` | Next launch |
| `background_frame_cap` | Background FPS limit | `0`, `30`, `60` | `0` | Live |
| `frame_rate_vrr` | FPS limit for VRR | `true`, `false` | `false` | Live |
| `frame_latency` | Frame queue limit | `off`, `1`, `2` | `off` | Next launch |
| `vram_limit_mb` | VRAM limit | 2048 – 2147483647 | `0` | Next launch |
| `alias_share` | Shared surface memory | `auto`, `on`, `off` | `auto` | Next launch |
| `texture_budget` | Texture budget | `game`, `reduced`, `auto` | `game` | Next launch |
| `zlib_cache_mb` | Decoded data cache | `auto`, `off`, `256`, `512`, `1024` | `auto` | Next launch |
| `driver_cache_trim` | Driver shader cache trim | `auto`, `off` | `auto` | Next launch |
| `shared_pressure` | Shared memory pressure (experimental) | `on`, `off` | `on` | Next launch |
| `world_targets_room` | Room for world entry (experimental) | `on`, `off` | `on` | Next launch |
| `copy_heap_mib` | Copy heap size | `auto`, `4`, `8`, `16` | `auto` | Next launch |
| `stream_pool_12g` | Large streaming pool | `on`, `off` | `on` | Next launch |
| `resizable_bar` | Resizable BAR | `on`, `off` | `on` | Next launch |
| `dlss_keep_sr` | Keep DLSS upscaler loaded | `auto`, `on`, `off` | `auto` | Next launch |

### Display

| Key | Setting | Values | Default | Applied |
| --- | --- | --- | --- | --- |
| `display.mode` | Display mode | `borderless`, `fullscreen`, `windowed` | `borderless` | Live |
| `display.lines` | Resolution | 720 – 2160 or `null` | absent | Next launch |
| `display.width` | Resolution | 320 – 16384 or `null` | absent | Next launch |
| `display.height` | Resolution | 320 – 16384 or `null` | absent | Next launch |
| `display.refresh` | Resolution | 1 – 1000 or `null` | absent | Next launch |
| `display.shape` | Aspect ratio | `16:9`, `screen`, `16:10`, `21:9`, `32:9` | `screen` | Next launch |
| `display.aspect` | Image fit | `wide`, `pillarbox`, `stretch`, `screen` | `screen` | Live |
| `display.wide_ui` | Ultrawide interface | `edges`, `centered` or `null` | absent | Next launch |
| `display.tearing` | Allow tearing | `true`, `false` | `true` | Next launch |
| `display.monitor` | Display | text or `null` | absent | Next launch |
| `display.monitor_id` | Display | text or `null` | absent | Next launch |
| `display.color_filter` | Color filter | `0`, `25`, `50`, `75`, `100` | `0` | Live |
| `display.hdr` | HDR | `auto`, `on`, `off` | `off` | Next launch |
| `display.hdr_look` | HDR look | `original`, `soft`, `contrast` | `original` | Live |
| `display.hdr_peak` | Peak brightness | `0`, `400`, `600`, `800`, `1000`, `1500`, `2000`, `4000` | `0` | Next launch |
| `display.hdr_paper_white` | Interface brightness | `80`, `100`, `120`, `150`, `180`, `200`, `250`, `300`, `400`, `500` | `200` | Live |
| `display.hdr_black` | Black level | `0`, `1`, `10`, `50`, `100`, `500`, `1000` | `0` | Next launch |
| `dolby_vision` | Dolby Vision | `auto`, `on`, `off` | `auto` | Next launch |
| `dolby_vision_hold` | Dolby Vision hold (experimental) | `off`, `on` | `off` | Next launch |
| `hdr_refresh` | HDR start refresh | `on`, `off` | `on` | Next launch |
| `first_person` | First-person view | `true`, `false` | `false` | Live |
| `first_person_fov` | First-person field of view | `0`, `70`, `75`, `80`, `85`, `90`, `95`, `100`, `105`, `110`, `115`, `120` | `0` | Live |
| `fov_on_foot` | Field of view on foot | `0`, `85`, `90`, `95`, `100`, `105`, `110`, `115`, `120` | `0` | Live |
| `fov_vehicle` | Field of view in vehicles | `0`, `85`, `90`, `95`, `100`, `105`, `110`, `115`, `120` | `0` | Live |
| `vignette` | Vignette | `true`, `false` or `null` | `true` | Live |
| `depth_of_field` | Depth of field | `true`, `false` or `null` | `true` | Live |
| `heat_haze` | Heat haze | `true`, `false` or `null` | `true` | Live |
| `dark_edges` | Dark screen edges | `true`, `false` or `null` | `true` | Live |
| `aim_vignette` | Aiming vignette | `true`, `false` or `null` | `true` | Live |
| `speed_vignette` | Speed vignette | `true`, `false` or `null` | `true` | Live |
| `film_grain` | Film grain | `true`, `false` or `null` | `true` | Live |
| `lens_flares` | Lens flares | `true`, `false` or `null` | `true` | Live |
| `cutscene_bars` | Black bars in cutscenes | `on`, `off` | `on` | Next launch |

### Controls

| Key | Setting | Values | Default | Applied |
| --- | --- | --- | --- | --- |
| `camera_turn` | Camera turn speed | `all`, `mouse`, `title` | `all` | Next launch |
| `truekeys` | Keyboard and mouse handled by, when TrueKeys is in the game’s folder | `truekeys` or Indica | `truekeys` | Next launch |
| `mouse_raw_reclaim` | Recover the mouse after overlays | `on`, `off` | `on` | Next launch |
| `vehicle_right_click` | Right click free in vehicles | `on`, `off` | `on` | Next launch |
| `ps5_feel` | PS5 haptics (experimental) | `off`, `auto`, `on` | `off` | Next launch |
| `xbox_light` | Xbox button light | `on`, `off` | `on` | Next launch |
| `rumble_glow` | Rumble glow | `on`, `off` | `on` | Next launch |
| `player_light` | Player light | `on`, `off` | `on` | Next launch |

### Sound

| Key | Setting | Values | Default | Applied |
| --- | --- | --- | --- | --- |
| `audio.device` | Output device | text or `null` | `default` | Live |
| `audio.device_name` | Output device | text or `null` | absent | Live |
| `audio.volume` | Volume | 0 – 100 or `null` | absent | Live |
| `audio.mute_unfocused` | Mute in the background | `true`, `false` | `false` | Live |
| `audio.channels` | Speakers | `auto`, `stereo`, `5.1`, `7.1` | `auto` | Live |
| `audio.latency` | Audio latency | `auto`, `low`, `safe` | `auto` | Live |
| `audio_cores` | Audio cores | `fast`, `primary`, `all` | `fast` | Next launch |
| `audio_realtime` | Real-time audio | `off`, `on` | `off` | Next launch |

### System

| Key | Setting | Values | Default | Applied |
| --- | --- | --- | --- | --- |
| `language` | Language | `system`, `en`, `fr`, `es`, `de`, `it`, `pt-BR`, `ru`, `pl`, `zh-CN` | `en` | Live |
| `console_request` | Console | `series-x`, `series-s` or `null` | absent | Next launch |
| `skip_intro` | Skip intro movies | `on`, `off` | `on` | Next launch |
| `process_priority` | Game priority | `normal`, `above_normal` | `normal` | Live |
| `cpu_placement` | Processor cores | `fast`, `title`, `free`, `auto`, `no-lpe` | `fast` | Next launch |
| `efficient_cores` | Efficiency cores (E-cores) | `pipelines`, `all`, `off` | `pipelines` | Next launch |
| `ccd_placement` | CCD placement | `ccd`, `split`, `off` | `ccd` | Next launch |
| `pipeline_workers` | Shader compiler threads | `0`, `1`, `2`, `4` | `0` | Next launch |
| `keep_awake` | Keep the screen on | `true`, `false` | `true` | Next launch |
| `indirect_guard` | Indirect draw guard | `off`, `on` | `off` | Next launch |
| `amd_glass_prepass` | Breakable glass prepass | `auto`, `on`, `off` | `auto` | Next launch |
| `recording_threads` | Rendering threads | `auto`, `5`, `6`, `7`, `8` | `auto` | Next launch |
| `weather_fix` | Weather fix | `on`, `off` | `on` | Next launch |
| `storm_rain` | Rain in thunderstorms | `on`, `off` | `on` | Next launch |
| `window_lights_fix` | Distant window lights fix | `on`, `off` | `on` | Next launch |
| `water_order` | Steady water ripples | `on`, `off` | `on` | Next launch |
| `trees_after_world` | Tree settings after the world loads | `on`, `off` | `on` | Next launch |
| `lod_yield` | Lower draw distance when streaming is full | `on`, `off` | `on` | Next launch |
| `fg_motion_blur` | Motion blur with frame generation | `on`, `off` | `on` | Next launch |
| `save_background` | Background saving | `on`, `off` | `on` | Next launch |
| `xma_lead_wait` | Audio decoder idle time | `on`, `off` | `on` | Next launch |
| `file_cache` | Windows file cache | `on`, `off` | `on` | Next launch |
| `zlib_decoder` | zlib decoder | `libdeflate`, `zlib-rs` | `libdeflate` | Next launch |
| `pool_loan` | Extra streaming memory | `on`, `off` | `on` | Next launch |
| `amd_wave32` | Wave32 compute (experimental) | `on`, `off` | `on` | Next launch |
| `barrier_merge` | Merge barriers | `on`, `off` | `on` | Next launch |
| `barrier_skip_reads` | Skip read-to-read barriers | `on`, `off` | `on` | Next launch |
| `transition_runs` | Join transition runs | `on`, `off` | `on` | Next launch |
| `coalesce_list_barriers` | Batch barrier calls | `on`, `off` | `on` | Next launch |
| `queue_layer_barriers` | Batch engine waits | `on`, `off` | `on` | Next launch |
| `coalesce_mixed_barriers` | Batch mixed barrier groups (experimental) | `on`, `off` | `on` | Next launch |
