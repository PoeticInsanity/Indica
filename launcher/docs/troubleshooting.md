# Troubleshooting

`Docs / Help / Troubleshooting`

The game stops, freezes, shows orange dots, runs short of memory or does not find your saves: what it means and what to do.

**On this page:** [The game stops with code 4](#the-game-stops-with-code-4) · [The game stops in the NVIDIA driver](#the-game-stops-in-the-nvidia-driver) · ["The game froze, then stopped by itself"](#the-game-froze-then-stopped-by-itself) · [Orange dots at night](#orange-dots-at-night) · [The graphics card fills up](#the-graphics-card-fills-up) · [PCs with 16 GB of memory](#pcs-with-16-gb-of-memory) · [Graphics driver](#graphics-driver) · ["This PC cannot run the game"](#this-pc-cannot-run-the-game) · [Preparing the shaders stops](#preparing-the-shaders-stops) · [Your saves do not show up](#your-saves-do-not-show-up) · [A file of Indica is missing or damaged](#a-file-of-indica-is-missing-or-damaged) · [The launcher window turns black or grey](#the-launcher-window-turns-black-or-grey) · [Variables for the in-game menu](#variables-for-the-in-game-menu) · [A file of Indica is missing or damaged](#a-file-of-coroq-is-missing-or-damaged) · [Variable for an Intel Arc or an AMD Radeon](#variable-for-an-intel-arc-or-an-amd-radeon) · [Variable for an Intel processor with two kinds of cores](#variable-for-an-intel-processor-with-two-kinds-of-cores)

Each section starts from what you see. To save what happened in a report you can share: [Logs and crash reports](crash-reports.md).

## The game stops with code 4

**The graphics card crashed or its driver was reset.** The game lost access to the card and cannot go on. With one of Windows' own codes instead of code 4, the window says **the graphics card stopped responding (driver reset or card lost).**
In `engine.log`, this stop reads `gpu.device-lost`; `coroq-cli explain gpu.device-lost` says the same.

1. Play again. The launcher says that the graphics card stopped responding, and asks how to go on. **Play normally** is the default. **One session with diagnostics (slower)** makes the report of a second crash say what the card was doing. On an Intel Arc card, the launcher does not ask: diagnostics are on for the next game only, and F9 says so.
2. If it stops again, save the report from that window: see [Report a problem](crash-reports.md#report-a-problem). Its system summary includes the Windows events around the crash.
3. If the PC check says the driver is old, update it. On an NVIDIA card, **Repair** also helps: see [Graphics driver](#graphics-driver).

> [!NOTE]
> **Detailed graphics card diagnostics** (Settings › Privacy, off by default) records them at the next start, once. It is slower: turn it on only when asked to.

## The game stops in the NVIDIA driver

The window says **The crash happened in the graphics driver.**, and the crash report names `nvwgf2umx.dll` with frame generation off. With frame generation on, the window first advises a session without it.

1. Update the driver: see [Graphics driver](#graphics-driver).
2. Start the game again.

> [!NOTE]
> Up to 1.5.1, the window also advised **Developer Mode** in Windows. The engine no longer uses it: if you turned it on for Indica, turn it off again. Search for "developer" in Windows' Settings.

## "The game froze, then stopped by itself"

The image froze, no new frame came, and the game's own watchdog closed it. The crash report names an access violation at that moment: that is how the watchdog stops the game, not what froze it.

- During a benchmark, the window adds **The game froze while the benchmark moved between two zones.** Run the benchmark again: what was prepared is kept, and the next run usually goes through.
- In a game, relaunch, then save the report with what you were doing.

## Orange dots at night

Bright orange dots appear around lights at night. One known cause is **Shared surface memory** (F10 › Graphics › Memory), when it is **On**. **Auto** does not share it, on any card: leave it there.

- The setting applies at the next start of the game.
- The launcher has the same row: game page › **Game settings** › **Graphics** › **Memory**.
- Forced to **On** with a card of 16 GB or more, the launcher warns in amber: "With 16 GB of VRAM or more, “On” can leave orange dots at night: Auto is enough."
- If dots remain with **Auto**, report it with the place and the time of day.

## The graphics card fills up

Late textures, stutter and frames over 100 ms, with the VRAM row of F9 close to the card's total. Most often on 8 GB cards.

- Under 12 GB of video memory, the launcher recommends the Series S profile, with less detailed textures on the cards that need it. See [Console and streaming memory](recommendations.md#console-and-streaming-memory).
- **Texture detail** (F10 › Quick settings, or Graphics): one or two levels down free video memory at once.
- **Streaming memory** (Game settings › Graphics › Memory): lower it if the card fills up; it applies at the next launch. In Series S it never goes under 3,500 MB.
- **VRAM for the game**, beside it: lower it if other programs also use the graphics card.
- Without Resizable BAR, the launcher's recommendation lowers streaming memory, texture detail or both by one level on some cards (the PC check says which): turn it on in the BIOS (it says how).
- Leave **Shared surface memory** on **Auto**: **On** usually takes more video memory.

The values the launcher picks for each card: [Recommended settings](recommendations.md).

## PCs with 16 GB of memory

The checks of this PC (Settings › This PC, and Help) have two rows for them.

- **RAM**: under 16 GB, "Low memory. 16 GB of RAM is recommended."
- **Memory for the game**: "34 GB needed, managed by Windows", or how much is free when the paging file has a fixed size or can't grow enough. The figure counts RAM and paging file together. It comes from the largest sessions measured with a 16 GB card.

When Windows has no more memory to give, the game stops, often while loading (exit code 6). Close the apps you do not use, and let Windows manage the paging file: the row has a button for it when the size is fixed. By hand: Start › type "View advanced system settings" › Performance: Settings › Advanced › Virtual memory: Change › "Automatically manage paging file size for all drives", then restart the PC. Even when Windows manages it, the paging file needs room on its drive, usually C:. If that drive is almost full, the game can still run out of memory: the row then says how many GB to free up.

Before **Play**, the same check says "Not enough memory to start the game", with what is needed and what is free, **Play anyway** and a button that depends on the cause, such as **Let Windows manage it** or **Free up space**. It does not ask again while the launcher stays open.

## Graphics driver

- **Graphics driver**, in the PC check, gives the version and its date. An NVIDIA driver shows as NVIDIA publishes it (621.14, not Windows' 32.0.16.2114). A driver more than a year old gets "This driver dates from …": install the latest one from the card's maker.
- After a driver update, the launcher says **Graphics driver updated**: the shaders prepared for the previous driver no longer apply. It prepares them again in the background, or says how many games are to be prepared, with **Prepare**.
- On an NVIDIA card, Indica's profile is checked before each game and applied again if it is missing or changed. If the engine sits in another NVIDIA profile, the launcher asks **Put the engine back in Indica's profile?**
- **Repair** (Settings › This PC › **Repair the NVIDIA settings**) applies the profile again, sets aside driver caches that are too large or outdated, and offers to remove what old installations left behind. Saves are never touched.
- **NVIDIA driver cache** › **Clear…** (Settings › Shaders and storage, NVIDIA cards) deletes the driver's cache of the engine; the driver creates a new one the next time the game starts, which takes longer.

More on the profile: [NVIDIA profile](nvidia-profile.md).

## "This PC cannot run the game"

The engine checked the PC before starting the game and stopped (exit code 2). The window says what is missing, and has no **Play again**: it changes nothing while the cause remains. In `engine.log` the stop reads `host.windows-too-old` or `host.gpu-unsupported`.

| Cause | What to do |
| --- | --- |
| Windows older than build 19044 | the engine does not start, to play or to prepare shaders: "Windows 10 21H2 (build 19044) or later required". Install the latest feature update with Windows Update: Windows 10 21H2/22H2, LTSC 2021, or Windows 11 |
| A graphics card that is too old: "Missing …" | the card lacks Direct3D 12 with Shader Model 6.6, enhanced barriers or Resource Binding Tier 3: an NVIDIA GTX 10, AMD Radeon RX 5000, Intel Arc or newer is needed. Update the graphics driver, then look at Settings › This PC again. No update helps where the launcher says that no driver adds these functions: an AMD Radeon older than the RX 5000 (RX 400, RX 500, Vega), or Intel graphics older than Arc |

## Preparing the shaders stops

- "Reading the game's shaders stopped (code …)."
- "The engine stopped twice while preparing (… of … done)."

Prepare them again: finished work is kept. If it happens again, check that your antivirus did not block `coroq-engine.exe` (Windows Security › Protection history). Allow it, restore it if it was quarantined, then start again.

## Your saves do not show up

Indica keeps your saves in `%LOCALAPPDATA%\Indica\data`, or in the folder set in Settings › Shaders and storage. An update neither moves nor deletes them, and a new version reads the same folder wherever you extract it. In [portable mode](settings.md#portable-mode), they are in Indica's own folder, under `portable\Local\Indica\data`: a new version has to go in that same folder.

Indica does not scan for saves in other programs and does not offer them automatically. To bring saves from another program or an earlier folder, choose the folder yourself:

1. Open the game's page, then **Saves**, and choose **Import…**.
2. Choose **A folder…**, then select the program's folder or its `data` folder. **Files or an archive…** takes a ZIP or single files.
3. If a save you have here is newer, Indica shows how far each side is, with its date, and you choose. Before it replaces anything, it copies the saves you have here: they are under **Copies**, on the same page.

To bring over saves or storage from an earlier installation, use the optional explicit opt-in data import in first-run setup or the **Profiles** pane. It is manual: you choose that installation's `data` folder yourself; no folder is discovered or offered automatically. It imports only validated saves and storage into a new profile (the current profile stays in use; existing profiles and saves are untouched) after a settings backup, and rolls back on failure. Other related variants are unknown and unsupported, and no live cross-version compatibility has been verified.

- "Windows can't find drive …": the drive that holds your saves is not connected. Connect it and open Indica again, then choose **Import…** › **A folder…** yourself if you want to import from it.
- "Another program is using one of these files": close that program, then try again.
- "These folders overlap", as Indica opens: it was installed or extracted in the folder of your saves. Put the program in another folder, such as `C:\Games\Indica`, and open it from there. Do not delete the folder of your saves.

## A file of Indica is missing or damaged

An antivirus, a full drive or a copy cut short can leave Indica without one of its files. The launcher says so when it opens and on the game's page, and offers **Repair**.

- **Repair** downloads the same version again, checks it against its published SHA-256, then replaces only the files that are missing or changed. Games, saves and settings stay. Nothing is replaced while a game runs.
- When one of the launcher's own files was replaced, it offers to restart.
- If the server does not respond, or no longer offers this version, download the latest Indica Setup from the Releases page of Indica's repository and run it. A portable copy: download the latest package there, close Indica, delete the `native\shader-replace` folder inside Indica's folder, then extract the package over it and let Windows replace the files. That folder only holds files of the package: your settings and saves are not in it.
- If the same file goes missing again, your antivirus removes it: restore it and allow Indica there (Windows Security › Protection history).

**Windows or an antivirus refuses to start one of these files.** They are not code-signed. The message names the file and the reason:

- "Smart App Control refuses programs that are not signed": this protection, on some Windows 11 PCs, allows no exception for a single program, so Indica only runs with it turned off (Windows Security › App & browser control › Smart App Control settings). It protects the whole PC, so the choice is yours. Recent Windows updates usually let you turn it on again later.
- "Your antivirus flagged … as a threat": allow the file in your antivirus, then start Indica again.
- "… is set to run as administrator": right-click the file › **Properties** › **Compatibility**, and uncheck **Run this program as an administrator**. Indica does not need administrator rights.

## The launcher window turns black or grey

After a game that ran out of VRAM, or a driver reset, the launcher's window can stop refreshing. It reopens by itself on the same page: at once if nothing runs, otherwise when the game, the benchmark, the shaders or the task in progress is over.

- While it waits: "The graphics driver restarted, so this window cannot refresh. It reopens by itself when the current task ends."
- Then: "The window was reopened: the graphics driver had been reset."
- After a second driver reset in a row, the window is rendered by the CPU instead of the graphics card.

If the game itself also stopped, see [The graphics card fills up](#the-graphics-card-fills-up).

## Variables for the in-game menu

Set one only when support asks. They are Windows environment variables: start the launcher again after setting one.

- `COROQ_F10_EXPAND=1` opens every fold.
- `COROQ_F10_APPLY=0` applies the changes that need a short pause by themselves, 1.5 s after the last one.
- `COROQ_CLI_WHILE_PLAYING=0` blocks setting and key changes made with `coroq-cli` while the game runs.
- `COROQ_F10_LISTS=0` brings back the arrows on the rows of names that open as a list, such as the upscaling mode.
- `COROQ_F10_SLIDE=0` makes the mark of the left column jump from page to page instead of sliding.
- `COROQ_F10_SECOND_PRESS=0` takes the second press of a double click even when something else has come under the mouse.
- `COROQ_RESTART_BY_QUIT=1` also puts a restart button above **Quit game**.
- `COROQ_PANEL_BESIDE_MENU=0` shows the menu over the F9 panel, wherever the panel is.
- `COROQ_PANEL_SMALL_BESIDE_MENU=0` hides the F9 panel when it is too wide to fit beside F10, instead of showing its simple view there.
- `COROQ_PANEL_LATENCY=0` takes the latency out of the F9 panel and of the launcher's Live view, and Indica no longer measures it.

## Variable for an Intel Arc or an AMD Radeon

It is for trials: Indica's own versions of some of the game's compute shaders run by themselves only where they were timed, and nobody has timed them on an Intel Arc. It is a Windows environment variable: start the launcher again after setting it.

- `COROQ_BY_HAND=1` runs them on an Arc or a Radeon too, except the few that the maker's compiler makes heavier than the game's.
- `COROQ_BY_HAND=0` leaves every one to the game's.

## Variable for an Intel processor with two kinds of cores

It is for trials, on a 12th to 14th generation Core or a Core Ultra. The graphics driver compiles some of the game's programs by itself while you play, and Windows may put that work on the fast cores, beside the game. We have not tried this variable on an Intel processor. It is a Windows environment variable: start the launcher again after setting it.

- `COROQ_DRIVER_BG_THREADS=slower` asks Windows to keep that work on the slower cores. It takes at least four of them; on any other processor it does nothing, and the log says so.
