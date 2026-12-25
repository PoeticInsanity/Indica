# Indica mods guide

`Docs / Mods / Mods guide`

Add mods and script hooks to a game, choose their order, and find out why one does not load.

**On this page:** [In short](#in-short) · [1. Installing a mod](#1-installing-a-mod) · [2. The Mods tab](#2-the-mods-tab) · [3. Script hooks: `coroq_on_title_mapped`](#3-script-hooks-coroq_on_title_mapped) · [4. Logs, and a mod that crashes](#4-logs-and-a-mod-that-crashes) · [5. Mods known to cause problems](#5-mods-known-to-cause-problems) · [6. Quick reference for agents](#6-quick-reference-for-agents)

For players, mod authors and their agents. French version: `mods.fr.md`.

## In short

- **Mod**: a DLL copied into the mods folder and loaded before the game.
- **Script hook**: a DLL kept in its own folder that receives the game before its first code, such as an `.asi` loader.
- **`.asi` files** are scripts: Indica does not load them itself. Add their loader as a script hook and put the `.asi` files in that loader's folder.
- Only the files you add load; each has its own switch.
- Indica never changes the game's files. Do not put DLLs in the game's folder, except [TrueKeys](f10-controls.md#truekeys), which goes there.

> [!WARNING]
> Mods and script hooks run with full rights on your PC: only use those from authors you trust.

## 1. Installing a mod

### Folders

| What | Where |
| --- | --- |
| Mods | `%LOCALAPPDATA%\Indica\mods` |
| Removed mods | `%LOCALAPPDATA%\Indica\mods\removed` |
| Script hooks | where you keep them: any folder of this PC, by absolute path (not a network path) |
| Lists and order | `%APPDATA%\Indica\settings` (`mods`, `scriptHooks`, `scriptHooksOff`; per game: `ownMods` and the same three) |
| Logs and crash reports | `%APPDATA%\Indica` |

### A mod

1. Open the game's page (its tile in the library, or its name in the side bar), then its **Mods** tab.
2. Click **Add a mod…**, or drop the `.dll` files on the tab. They are copied into the mods folder and turned on.
3. Mods that are on load in the order shown. To change it, drag a line, or use **Move up** and **Move down** in its menu (Alt+Up, Alt+Down on the keyboard).
4. Start the game. When a mod did not load, its line says why after the game.

You can also copy a `.dll` into the mods folder yourself (**Folder** opens it): the tab follows the folder on its own, and the new file stays off until you turn it on.

### A script hook

1. Keep the hook with its own files in a folder of its own, for example `D:\Mods\my-hook\`. Leave it there: Indica uses it in place.
2. Click **Add a mod…** and pick its `.dll`. Indica reads the file, sees `coroq_on_title_mapped`, and marks the line **Script hook**. Script hooks load after the mods, in the order shown.
3. Removing a script hook only takes it off the list: its files stay where they are.

> [!IMPORTANT]
> A script hook must export `coroq_on_title_mapped` ([section 3](#3-script-hooks-coroq_on_title_mapped)). A DLL without it is added as a mod.

### `.asi` scripts

An `.asi` file is a DLL meant for an `.asi` loader. Indica has no `.asi` loader of its own:

1. Add the loader (for example a ScriptHook core, `shvi_core.dll`): it is a script hook.
2. Put the `.asi` files where that loader reads them (for ScriptHook: its `plugins\` folder, beside it).
3. The loader writes its own log beside it (ScriptHook: `shvi.log`).

`.asi` files dropped on the Mods tab are not added; the tab says what loads them.

Loaders that pose as a Windows DLL in the game's folder (`dinput8.dll`, `version.dll`, `winmm.dll`…) are not used: Indica loads the game itself. Use a script hook.

### Load order

1. Indica sets its own hooks on the game.
2. Mods load, in the order of the list.
3. Script hooks load, in the order of the list; each one's `coroq_on_title_mapped` is called as soon as it is loaded.
4. The game's DLLs start, then its first code runs.

> [!NOTE]
> A mod or script hook that fails is written in the log and left out; the game still starts.

### All games, or one game

- **The common list** is used by every game without its own list. A game's **Mods** tab shows it while **This game's own list** is off, and what you change there applies to every game that follows it.
- Turn on **This game's own list** in a game's **Mods** tab: that game loads only its own list; the common list no longer applies to it. Its list starts as a copy of the common one. Turn it off to go back to the common list.
- Changes apply at the next launch. The lists cannot be changed while a game is running.

### During a benchmark

The benchmark disables your mods and script hooks and loads only its own hook; your lists are back for the next game. A benchmark therefore never measures a mod. To see what a mod costs, play the same place with and without it, with the performance panel (F9).

## 2. The Mods tab

The **Mods** tab of a game's page is that game's:

- **Add a mod…** and **Folder**, at the head of the list. `.dll` files can also be dropped on the tab.
- **The list**: each line gives the name (the DLL's description, else its file name), the file, its version and size, the menu and the switch. **Script hook** marks the DLLs that receive the game. The mods that are on come first, in their load order. A mod that is on but no longer in the folder says so.
- **A line's menu**: **Move up**, **Move down**, its folder, **Remove…**.
- **Under a line**, after a game, when something went wrong, read in `session.log`:
  - **Not loaded last time**, with the reason in plain words; the engine's own line shows when you point at it ([section 4](#4-logs-and-a-mod-that-crashes)).
  - **Likely in conflict with another script hook**: two or more script hooks were loaded, and the `shvi.log` beside this one, written during that game, says it could not hook the game.
- **This game's own list**: off, the tab shows and changes the common list; on, it changes this game's list alone.
- **Play once without mods**: starts this game now without its mods and script hooks; they stay on for the next session.
- **Removed mods**, at the foot, when there are any: mods taken off go to `mods\removed`, never deleted without asking. **Put back** returns one; **Delete…** asks again before erasing it. Adding a file whose name is already there asks first, and the earlier file goes to the removed ones.
- **TrueKeys**: whether this keyboard and mouse mod is in the game's folder, its version, a link to its page, and who handles the keyboard and the mouse, TrueKeys or Indica. Indica does not install it.
- **Mods guide**: this file.

## 3. Script hooks: `coroq_on_title_mapped`

Indica calls one function in each script hook, once:

```c
#include <stdint.h>
#include <wchar.h>

typedef struct CoroqTitleInfo {
    uint32_t struct_size;    /* 32 today; read only what you know */
    uint32_t version;        /* 1 */
    void *image_base;        /* where the game's executable is mapped */
    uint64_t image_size;     /* its size in memory (SizeOfImage) */
    const wchar_t *exe_path; /* absolute path of the game's executable, UTF-16, valid for the whole game */
} CoroqTitleInfo;

__declspec(dllexport) int32_t coroq_on_title_mapped(const CoroqTitleInfo *info);
```

- When: on the engine's start-up thread, after the game is mapped and its imports bound, after Indica's own hooks and the mods, before the game's DLLs start, its TLS callbacks and its entry point.
- Return 0. Any other value is logged as `refused: mapped-title callback returned <n>`; the DLL stays loaded.
- Without the export, the hook is logged as `refused: missing mapped-title callback`. Its `DllMain` has already run by then.
- Check `version` (1) and `struct_size` (32 or more) before reading.
- Return quickly. Do not wait for the game in the callback: the game has not started yet. Start your own thread to wait for it.
- Keep `DllMain` short (the Windows loader lock is held).
- Build for x64. A 32-bit DLL is refused (`os error 193`).
- The game is the console build. Addresses taken from another version do not apply: check the build you target (for example its executable's PE timestamp) and stay inert on any other.

> [!NOTE]
> A mod (a DLL of the mods folder) gets no call from Indica: only its `DllMain` runs, before the game's first code. To work on the game, write a script hook.

For scripts and agents that start `native\coroq-engine.exe` themselves, the launcher passes the lists in two variables (it sets or clears them at every launch, from its lists):

| Variable | Value |
| --- | --- |
| `COROQ_MODS` | file names of the mods folder separated by `;`, in load order (`all`: every DLL there, by name) |
| `COROQ_LOAD_DLLS` | absolute paths of the script hooks separated by `;`, in load order |

`coroq-cli launch` uses the launcher's lists, like the Play button.

## 4. Logs, and a mod that crashes

### Where to look

| What | Where |
| --- | --- |
| The last game's engine log | `%APPDATA%\Indica\session.log` (the game before: `session-previous.log`). Kept while Settings › Privacy › **Session log** is on (the default). |
| Live, during a game | Settings › Privacy › **Log window**: mods and script hooks are among the lines it shows by default. |
| Crash reports | `%APPDATA%\Indica\crash-<date>-<time>.txt`, with a `.dmp` beside it (the 20 latest are kept). |
| A ScriptHook's own log | `shvi.log`, beside its `.dll` |
| The launcher's log | `%APPDATA%\Indica\launcher.log` |

### The lines in `session.log`

One line per mod and per script hook, loaded or refused (the engine writes paths with doubled backslashes):

```
mod            "C:\\…\\Indica\\mods\\free-camera.dll" loaded
mod            "loose-files.dll" refused: file missing from mods folder
host dll       "D:\\Mods\\my-hook\\shvi_core.dll" loaded
host dll       "D:\\Tools\\trainer.dll" refused: missing mapped-title callback
```

| Reason | Meaning | What to do |
| --- | --- | --- |
| `file missing from mods folder` | the mod is on, but its file left the folder | put it back, or turn it off |
| `expected a .dll file name` | not a DLL name | only `.dll` files are mods |
| `missing mapped-title callback` | a DLL without `coroq_on_title_mapped`, given as a script hook | add it as a mod, or ask its author for an Indica script hook |
| `mapped-title callback returned <n>` | the script hook refused the game (often: another build of the game) | read the hook's own log |
| `… (os error 126)` | the DLL, or one it needs, was not found (a missing runtime, a file that should be beside it) | install what it needs; keep a hook's files beside it |
| `… (os error 193)` | not an x64 DLL | use its 64-bit build |
| `… (os error 1114)` | its `DllMain` failed | ask its author |

> [!NOTE]
> The text before `(os error <n>)` is Windows' own message, in Windows' language: go by the number.

### When the game stops

1. **The game stopped unexpectedly**: what happened, what to do, and **Play once without mods** when mods were loaded. "The game froze, then stopped by itself" means the game stopped responding and its own watchdog closed it. A mod or a script that waits on the game is a usual suspect.
2. **The crash report** (`crash-<date>-<time>.txt`). Its first lines:

   ```
   cause: crash|device-removed|hang|out-of-memory|unsupported|other
   code: 0x…
   engine: coroq <version> <commit>
   console: series-x|series-s
   time: <UTC>
   summary: <one sentence>[ Third-party modules in the game: <names>.]
   ```

   The detail lists `third-party modules (<n>, a fault may be theirs): …`: every module that is not Windows', the graphics driver's, Indica's or the game's own. Your mods, script hooks and their `.asi` are there, and so are injectors and overlays started on their own (marked `(overlay)`). `(mapped as the title's, not in the game's package)` marks a DLL added to the game's folder, or one of the game's replaced. A frame of your DLL in the backtrace is a strong sign.
3. **Narrow it down.** Turn off every mod and script hook (or give the game its own empty list), play the same place again, then turn them back on half at a time.
4. **ScriptHook-type hooks**: read their `shvi.log`. `required signatures missing for title build …; staying inert`: built for another version of the game. `tick hook failed; staying inert`: another hook got to the game first.
5. **Report it.** **Help** › **Report a problem** saves a ZIP of the logs and crash reports on this PC. Say which mods and versions were on. If it only happens with one mod, tell its author first.

Engine exit codes: 0 normal, 1 start-up error, 2 this PC or Windows refused, 3 crash, 4 graphics card lost, 5 hang, 6 out of memory.

## 5. Mods known to cause problems

- **Two ScriptHook-type script hooks in one game.** Only the first one can hook the game. The second one's `shvi.log` says `0 raw hits`, `tick needs the script_call detour…` and `tick hook failed; staying inert`, and the Mods tab says it is **likely in conflict** with the other. Keep one.
- **Trainers, injectors and overlays started on their own**, outside the Mods tab. They enter the game without Indica knowing, stay during a benchmark (close them first), and show up in crash reports as third-party modules. NVIDIA's capture module (`nvspcap64.dll`) is in many reports: the NVIDIA app loads it even with its overlay off, and it is not a cause by itself.
- **ReShade and its add-ons** (`.addon`, `.addon64`). The Mods tab does not load ReShade, and ReShade in the engine's process (DLSS, frame generation, the F10 menu) is untested and unsupported.
- **sov87's weather fix.** It corrects the game's own logic (weather, seasons): it is a game mod, not a fault of Indica, since the game behaves the same way on console, and Indica does not build it in. It needs ReShade, which the Mods tab does not load: ReShade add-ons are not supported, whereas a mod DLL or a script hook loads before the game's first code.
- **Mods made for another version of the game** (another platform or another build): their addresses do not match. A careful one stays inert and says so in its log; others crash.
- **DLLs in the game's folder**: proxy loaders (`dinput8.dll`, `version.dll`…) are not used, and a DLL added there or replacing one of the game's is named in crash reports. Keep the game's folder as installed. [TrueKeys](f10-controls.md#truekeys) is the exception: it replaces the game's FidelityFX loader and Indica knows it.
- **32-bit DLLs**: refused (`os error 193`).

## 6. Quick reference for agents

- Mods folder: `%LOCALAPPDATA%\Indica\mods`; removed: `mods\removed`; settings: `%APPDATA%\Indica\settings` (JSON: `mods` = file names, `scriptHooks` = absolute paths, at most 16, `scriptHooksOff` = those kept but turned off; `library[].ownMods`, `library[].mods`, `library[].scriptHooks`, `library[].scriptHooksOff`).
- Engine variables: `COROQ_MODS` (`;`-separated file names, or `all`), `COROQ_LOAD_DLLS` (`;`-separated absolute paths). The launcher sets or clears both at every launch, from the game's list or the common one; a benchmark run clears `COROQ_MODS` and sets `COROQ_LOAD_DLLS` to its own hook only.
- Script hook export: `int32_t coroq_on_title_mapped(const CoroqTitleInfo *)`, C ABI, x64, return 0; struct `{u32 struct_size = 32; u32 version = 1; void *image_base; u64 image_size; const wchar_t *exe_path}`.
- Load order: Indica's hooks → `COROQ_MODS` in order → `COROQ_LOAD_DLLS` in order (load, then callback) → the game's DLLs, TLS callbacks, entry point.
- Log lines (`%APPDATA%\Indica\session.log`): `^\s*(mod|host dll)\s+"(.+)"\s+(loaded|refused: <reason>)$`; also `mods           no DLLs found` (with `all`).
- Crash report: `%APPDATA%\Indica\crash-YYYYMMDD-HHMMSS.txt` (+ `.dmp`); header keys `cause`, `code`, `engine`, `console`, `time`, `summary`; detail line `third-party modules (<n>, a fault may be theirs): <names>` or `third-party modules: none`.
- Exit codes: 0 normal, 1 start-up, 2 refused PC, 3 crash, 4 card lost, 5 hang, 6 out of memory.
