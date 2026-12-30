# Logs and crash reports

`Docs / Help / Logs and crash reports`

Find the logs, read what the launcher says after a stop, and save a report you can share if you wish.

**On this page:** [Where the logs are](#where-the-logs-are) · [What the launcher keeps](#what-the-launcher-keeps) · [Log window](#log-window) · ["The game stopped unexpectedly"](#the-game-stopped-unexpectedly) · [The crash report](#the-crash-report) · [Report a problem](#report-a-problem)

## Where the logs are

Everything is in `%APPDATA%\Indica`: **Help**, then **Open** under **Logs**.

| File | Content |
| --- | --- |
| `session.log` | the engine's output during the last game |
| `session-previous.log` | the same, for the game before |
| `engine.log`, `engine.*.log` | the engine's own log, and its four earlier sessions |
| `launcher.log` | the launcher: its starts, the games it launched, what it changed |
| `precompile.log`, `precompile-engine.log` | the shaders: what was prepared, and the engine's messages |
| `crash-<date>.txt` | the engine's crash report, one per abnormal stop |
| `crash-<date>.dmp` | the memory snapshot of that stop |
| `launcher-crash-<date>.txt` | the launcher's own crash report |
| `benchmarks\<date>\` | each benchmark run, with the benchmark's logs |

Saves, caches and mods live in `%LOCALAPPDATA%\Indica`. In [portable mode](settings.md#portable-mode), both folders are in Indica's own, under `portable`.

> [!NOTE]
> The 20 most recent crash reports are kept, each with its snapshot; older ones are deleted.

## What the launcher keeps

Settings › **Privacy** decides what is written:

| Setting | What it does |
| --- | --- |
| **Session log** | keeps the last two games' logs, for crash reports. On by default |
| **Log window** | opens with each game. Off by default; **Open** shows it now |
| **Detailed graphics card diagnostics** | for graphics card crashes, at the next start only: the report then says what the card was doing. Slower; off by default |
| **Texture streaming timing** | logs each mip level, from its request to its first display. Off by default |

**Logs**, in **Help**, gives them back:

| Row | What it does |
| --- | --- |
| **Folder** | **Open** shows `%APPDATA%\Indica` |
| **Summary of this PC** | **Copy** takes the version, the card, its driver, the checks and the last session, to paste in a message: no path, no name |
| **Diagnostics** | **Export…** saves every part below as a ZIP that stays on this PC |

**Delete the logs…** is in Settings › **Shaders and storage**, in the menu of the logs' row: the logs and crash reports go; settings, saves and shaders stay.

From a command prompt, `Indica.exe --dump-logs [folder]` saves the diagnostics without opening the window.

## Log window

The engine's lines, live during a game, in the launcher's theme and language.

- Each line: its local time, its level in colour (Info, Warnings, Errors), its short source and its text.
- By default, the essentials: shader preparation, mods and script hooks loaded, settings applied, the game's window and screen, warnings and errors. **Technical details** adds each second's frame figures, each replaced shader and the engine's start table.
- The filters by level, the search (Ctrl+F), **Copy** (the selection, else the lines shown), **Save…** (every line, as text), the logs folder and **Pause scrolling**. Scrolling up pauses it too.
- Its head says where the game stands: **Preparing shaders** N / M, **Starting…**, **In game**, **Stopped (code N)** with the reason.
- Outside a game, **Open** shows the last session (`session.log`). **Playing**, on the Play button, opens it in one click.
- An error opens it by itself: minimized while the game shows, in front when the game stops on an error.

The raw log stays in `session.log`.

## "The game stopped unexpectedly"

When a game ends with a code other than 0, the launcher opens a window.

- The game, and how long it ran.
- What happened, in plain words, then what to do. If the game cannot start on this PC, the window says why; the main button then opens the place to fix it, and **Report a problem** moves to **Details**.
- **Play again**, or **Play once without mods** when mods were loaded, and **Report a problem**: see [Report a problem](#report-a-problem).
- The saves from before the session are in the game's **Saves** tab, under **Copies**.
- When the whole PC froze or restarted, no window can open then. The launcher says at its next start that the last session did not end normally, with **Report a problem**. If Windows is set never to restart a graphics card that stops responding (`TdrLevel` at 0), it says so too: that setting turns such a stop into a freeze of the whole PC.
- **Details**: the exit code, the module at fault when it is known, the engine's own sentence, the crash report's path and the last lines of `session.log`; **Open the report**, **Copy a summary** (versions, cause, code, duration and the last calls: no path, no name), **Logs folder**, **Check this PC**.

| Exit code | The cause |
| --- | --- |
| 0 | the game closed normally. |
| 1 | the engine could not start: a file or folder is missing, or access was denied. |
| 2 | this PC or this version of Windows does not meet the engine's requirements. |
| 3 | the engine crashed on an unexpected error. |
| 4 | the graphics card crashed or its driver was reset. |
| 5 | the game stopped responding and was closed. |
| 6 | the PC ran out of memory (system or video memory). |

Codes that come from Windows rather than the engine:

| Code | The cause |
| --- | --- |
| `0xC0000005`, `0xC00000FD` | the engine stopped on a memory access error. |
| `0xC0000374` | Windows found a damaged block of the game's memory. The module shown is the one that found it, not always the one that damaged it. |
| `0xC0000135`, `0xC0000142`, `0xC000007B` | a library (DLL) is missing or could not load. |
| `0xC000013A` | the game was closed by Windows or another program. |
| `0x887A0005`, `0x887A0006`, `0x887A0007`, `0x887A0020` | the graphics card stopped responding (driver reset or card lost). |

- After `0xC0000374`, the next launch watches the game's memory by itself. If a block gets damaged, a notice names the library it belongs to once the game is closed, with **Report a problem**.
- After a freeze that the game's watchdog ended, the cause reads "the game froze, then stopped by itself.", whatever the code.
- On code 2 the title becomes **This PC cannot run the game**, with what is missing and no **Play again**: it changes nothing while the cause remains.
- When the unlock of multiple frame generation was turned off after the stop, the window says so, with **Turn back on**. The same goes for FSR 4 chosen on a card other than a Radeon RX 9000: the launcher sets it back to Auto.

What to do for each cause: [Troubleshooting](troubleshooting.md).

## The crash report

**Open the report** opens `crash-<date>.txt`. Its first lines:

```text
cause: crash|device-removed|hang|out-of-memory|unsupported|other
code: 0x…
engine: coroq <version> <commit>
console: series-x|series-s
time: <date and time, UTC>
summary: <one sentence>
```

- `summary` is the engine's sentence. When a mod acted on the game, it adds "A game mod was active: …". When other programs' DLLs were in the game (a trainer, an overlay, a mod or a script hook you chose), it adds "Third-party modules in the game: …": the stop may come from them.
- After an empty line, the detail: the graphics card and its driver, the thread that stopped, each third-party module and game mod, the exception, a short backtrace, the game's script that was running (`script:`, by its number and its place in it, the same for every player), the state of frame generation and of the driver's background work, and the last 200 log lines. After `0xC0000374`, what each thread had just asked of the graphics driver, in place of the log lines.
- Beside it, `crash-<date>.dmp`, a memory snapshot of at most 24 MB. There is none for a start-up error or a PC that does not meet the requirements.

Mods that cause stops: [Mods](mods.md).

## Report a problem

**Report a problem** is the button at the top of **Help**. The "The game stopped unexpectedly" window has it too, and so does each stop under **Recent problems**, in Help. **Export…**, under **Logs**, opens the same window with every part and nothing to describe.

> [!NOTE]
> Nothing is sent: the report is a ZIP that stays on this PC until you share it yourself.

| Part | Content |
| --- | --- |
| **Engine log** | the current and previous session logs |
| **Last benchmark run** | the benchmark's logs and the results |
| **Crash logs** | the crash reports found |
| **Shader logs** | what was prepared, and the engine's messages |
| **Launcher log** | launcher starts, sessions and the engine profile used |
| **System summary** | GPU, driver, Windows, memory, the PC check, TrueKeys if it is installed, Indica's and the game's settings, and what Windows logged about the graphics card, the engine and the PC's sudden restarts around the last stop |

From Help, the engine log, the shader logs, the launcher log and the system summary are on. After a stop, and with **Export…**, every part found is on.

1. Say **what happened, and when**. It goes into the ZIP as `problem.txt`, masked like the rest. Leave out anything personal.
2. Choose the parts. **Preview as text** shows a summary with the end of the engine log, masked, that you can edit and copy instead.
3. **Save report…** writes one ZIP in a folder you choose; its `README.txt` lists what was left out. **Show in folder** then shows it.
4. To ask for help, attach the ZIP yourself to your message to the Indica project (link in Settings › About). Sharing it is your choice: it is a plain ZIP you can read first.

Reports that an earlier version kept for sending stay on this PC and are never sent.

### What is masked

Private paths, user and computer names and tokens are masked, in your own words too; of a long log, only its start and its end are kept, with a line that says how much is missing between them. E-mail addresses become `[e-mail]`; a link keeps only its site; IP addresses and identifiers are masked. Game files and saves are never included.
