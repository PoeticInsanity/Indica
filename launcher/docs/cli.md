# coroq-cli: the launcher for scripts and agents

`Docs / Command line / coroq-cli`

`coroq-cli.exe`, beside `Indica.exe` in the package, runs the launcher's own work without its window: the same
library, shaders, games and benchmark, with text or JSON output and an exit code a script can trust.

Français : [cli.fr.md](cli.fr.md)

**On this page:** [Usage](#usage) · [Commands and options](#commands-and-options) · [Output: text, JSON, table, CSV](#output-text-json-table-csv) · [While a game runs](#while-a-game-runs) · [This PC, crashes and logs](#this-pc-crashes-and-logs) · [Changes: settings, saves, mods, shaders, keys](#changes-settings-saves-mods-shaders-keys) · [Mods: check, add, status](#mods-check-add-status) · [Offline release notes](#offline-release-notes) · [Exit codes](#exit-codes) · [Errors and reasons](#errors-and-reasons) · [What it prints: JSON (`--json`)](#what-it-prints-json-json) · [The settings the command line knows](#the-settings-the-command-line-knows) · [Sweep: which settings change performance](#sweep-which-settings-change-performance) · [Matrix: several settings in one job](#matrix-several-settings-in-one-job) · [Results](#results) · [Captures](#captures) · [AI agents](#ai-agents) · [Files](#files) · [Examples](#examples) · [See also](#see-also)

## Usage

```text
coroq-cli <command> [arguments] [options] [--json]
```

For example, the library, then the help of one command in French:

```powershell
coroq-cli list --json
coroq-cli help bench --lang fr
coroq-cli doctor --format table
```

For the tools available to AI agents through the local MCP server (`coroq-cli mcp`), see [mcp.md](mcp.md).

- **One engine on the card at a time.** A command that starts an engine (`prepare`, `warmup`, `launch`, `bench`,
  `settings apply`) refuses (code 4) while an engine runs or the launcher's window is busy with a game, its shaders or
  a benchmark. An idle window steps aside for an AI agent's job, as for Steam, and opens again at its end.
- **Reads need no lock.** `list`, `config`, `status`, `schema`, `changelog`, `version`, `settings` (catalogue, `get`, `validate`),
  `profile`, `results`, `sessions`, `shots`, `live`, `recommend`, `vram`, `doctor`, `crash`, `logs`, `saves list`, `mods list`,
  `mods check`, `mods status`, `mods add --dry-run`, `shaders status`, `controls export` and `stop` answer while the window is open or a game runs, and never start an engine.
  An agent's `list` gives each game's title and number, never its executable's path.
- **Changes ask first.** `settings set`, `settings reset`, `recommend --apply`, `saves snapshot`, `saves restore`, `mods add`, `mods enable`,
  `mods disable`, `shaders clear`, `controls import` and `stop-game` ask before they change anything, whoever runs them
  (a script as well as an AI agent), and keep a backup first. Typed in a terminal window, the command asks there: `y`
  allows, anything else refuses. From a script, or for an agent, Indica asks in its consent dialog, on the PC's screen.
- Nothing else starts: no update, notice, tour or upload, and no shaders in the background.
- **A console or a pipe.** The text and the JSON go to the console `coroq-cli` runs in, or to the file or pipe it writes
  to; Ctrl+C in the console ends the command.
- `coroq-cli help <command>` (or `coroq-cli <command> --help`) prints that command's help; `coroq-cli help` the whole of it;
  `--lang en|fr` its language.

## Commands and options

| Command | What it does |
| --- | --- |
| `coroq-cli list [--json]` | The library: number, title, console, shader state. |
| `coroq-cli prepare <game> [--level essential\|complete] [--console C] [--json]` | Prepares the game's shaders. |
| `coroq-cli warmup <game> [--console C] [--json]` | Prepares every shader of the game, as the launcher does: on a new installation the hidden pass reads them first, then comes Essential, then the rest. |
| `coroq-cli launch <game> [--profile P] [--console C] [--json]` | Starts the game and waits for its end. |
| `coroq-cli bench <game> [--zones 1,2\|all] [--warm] [--profile P] [--console C] [--json]` | The built-in benchmark: every zone, or those given; `--warm` flies them once first, unmeasured. |
| `coroq-cli bench <game> --sweep <setting> [--values a,b] [--zones 1,2\|all] [--reference-runs 1-5] [--profile P] [--console C] [--json]` | One short run for each value of a setting, against the reference (see [Sweep](#sweep-which-settings-change-performance)). |
| `coroq-cli bench <game> [--set k=v]... [--matrix M \| --matrix-file -] [options] [--json]` | A matrix of settings (see [Matrix](#matrix-several-settings-in-one-job)); `--matrix-file -` reads it on the standard input. |
| `coroq-cli settings [--scope graphics\|title\|engine\|all] [--json]` | The settings' catalogue: keys, values, default, when each applies, the variable that overrides it, its constraints (see [The settings the command line knows](#the-settings-the-command-line-knows)). |
| `coroq-cli settings get <game> [--json]` | The game's values in effect, the values its file holds that the engine refuses, the settings a variable imposes. |
| `coroq-cli settings validate - [--json]` | Settings on the standard input checked key by key: a preset, graphics.json's fields, or the catalogue's keys and values (and their constraints). |
| `coroq-cli settings apply <game> --profile P [--json]` | Writes the profile into the game's own settings, after a backup in `agent\backups\`. The player allows it first in Indica's dialog. |
| `coroq-cli settings restore <game> [--backup ID] [--json]` | Puts a backup back (the latest by default). The player allows it first. |
| `coroq-cli config [--json]` | This PC: cards (VRAM, budget, driver and its date, Resizable BAR, GPU upload heaps, DXR, mesh shaders, SM 6.6), processor (cores, threads, 3D V-Cache), memory and paging file, Windows, displays, hardware scheduling, power plan, power mode, battery; what the engine saw of each game (`capabilities.json`, filtered). |
| `coroq-cli status [<game>] [--wait-prep [--timeout S]] [--json]` | What runs (an engine, the window and its state, an agent's job), each game's shaders (`ready`, `partial`, `building`, `needed`), `complete_left`, `prep_incomplete`, the welcome screens passed. `--wait-prep` waits while the game's shaders are being prepared. |
| `coroq-cli schema [--json]` | The keys of every JSON line, the exit codes and their families, the error codes, the `reason_id` values, the settings and their constraints. |
| `coroq-cli explain [<code>] [--json]` | What an error code means and how to repair it; without a code, every code with its exit number (see [Errors and reasons](#errors-and-reasons)). |
| `coroq-cli changelog [version] [--lang CODE] [--json]` | Read one release's notes, shipped with the launcher or kept from an update check. |
| `coroq-cli profile list \| show <name> \| save <name> (--from - \| --set k=v...) \| delete <name>` | The agents' profiles, in `agent\profiles\`, apart from the player's presets. `list` also names the files there that cannot be used, and why (`unusable`). Saving over another profile and deleting ask first; a new profile asks only when an agent saves it. |
| `coroq-cli results list [--limit N] \| show <id> [--detail full] \| compare <a> <b> \| frames <id> [--zone Z] [--step-ms 100] [--offset N --limit N]` | The benchmarks' results (see [Results](#results)). |
| `coroq-cli sessions list [--limit N] \| show <id>` | The measured sessions ("Measure this session"). |
| `coroq-cli shots list <id> \| get <id> <name> [--max-width 1280] [--crop x,y,w,h] \| pair <a> <b>` | A run's captures (see [Captures](#captures)). |
| `coroq-cli stop [--json]` | Stops the AI agent's job under way: it ends with code 5. |
| `coroq-cli results csv <id> [--offset N] [--limit M] [--json]` | A page of the run's `frames.csv` (1000 lines at most), and where the next starts. |
| `coroq-cli live [--watch [--count N] [--interval S]] [--json]` | While a game runs: displayed and rendered fps, frame time, 1% low, what limits it, VRAM used and budget, shader compilation, upscaler (see [While a game runs](#while-a-game-runs)). |
| `coroq-cli stop-game [--json]` | Stops the game under way, as Esc then Quit does. The player allows it first. |
| `coroq-cli recommend <game> [--apply] [--json]` | The settings advised for this PC, each change with its reason; `--apply` writes them after a backup, the player allowing it first. |
| `coroq-cli settings set <game> key=value... [--json]` | Changes some of the game's settings by the catalogue's keys, after a backup in `agent\backups\`; `key=default` puts one back. The player allows it first. |
| `coroq-cli settings reset <game> [--json]` | Puts the game's settings back to the advice for this PC (every other setting at its default), after a backup. The player allows it first. |
| `coroq-cli vram <game> [--set k=v]... [--json]` | The video memory the game's settings ask for on this card (Indica's fit model), with `--set` values tried on a copy. |
| `coroq-cli doctor [--json]` | This PC's checks and how to fix each (see [This PC, crashes and logs](#this-pc-crashes-and-logs)). |
| `coroq-cli crash list [--limit N] \| show <id> [--json]` | The engine's crash reports: cause, faulting module, summary; `show` adds the report itself, masked. |
| `coroq-cli logs [--launcher\|--engine] [--tail N] [--json]` | The end of `launcher.log` (the default) or `engine.log`, 200 lines by default (5000 at most), masked. |
| `coroq-cli saves list <game> \| snapshot <game> \| restore <game> <id> [--json]` | The saves' snapshots; `snapshot` takes one, `restore` puts one back after keeping the current saves as a snapshot. Both ask the player first. |
| `coroq-cli mods list \| status \| enable <name> \| disable <name> [--json]` | The mods and the script hooks, and whether each is on; `status` says what the last session did with each. A change applies from the next start and asks the player first. |
| `coroq-cli mods check <path> \| add <path> [--dry-run] [--replace] [--json]` | `check` reads a mod on this PC, a `.dll`, an `.asi` or a folder, without running it; `add` puts it in its place, the player allowing it first; `--dry-run` only says what `add` would do (see [Mods: check, add, status](#mods-check-add-status)). |
| `coroq-cli shaders status [<game>] \| clear <game> [--json]` | Each game's shaders and the cache's size; `clear` empties the game's console cache (the next start prepares again), the player allowing it first. |
| `coroq-cli controls export \| import - [--json]` | The keys (the shared sections of `overlay.toml`) as JSON; `import -` reads `{"bindings": {...}}` on the standard input and writes it into every key file, after a backup. |
| `coroq-cli version [--json]` | The launcher's version, its channel and the engine's build. |
| `coroq-cli open data\|logs\|captures\|saves\|shaders` | Opens that folder in Explorer. For the player only: refused to an agent (`not_for_agents`). |
| `coroq-cli help [<command>]` | One command's help, or all of it. |
| `coroq-cli completion powershell\|bash\|zsh` | A tab-completion script for the shell (see [Output](#output-text-json-table-csv)). |

- `<game>`: its number in `list`, its title, or the path of its executable.
- `<id>`: `run:<folder>`, `sweep:<folder>`, `sweep:<folder>/step-<n>`, `run:<folder>/run-<k>` (a series' run), as
  `results list` gives them; a capture is `shot:<folder>/<name>`, a job `job:<date>-<time>-<hex>`, a crash report
  `crash:<name>` (`crash list`), a snapshot of the saves `save:<name>` (`saves list`).
- `C`: `series-x` or `series-s` (default: the game's own console).
- `P` (`--profile`): a preset saved in the launcher (its name) or an agent's profile (its name), never a file: an
  exported preset goes in through Indica's Profiles, or as an agent's profile (`profile save NAME --from - < file.json`).
  For `launch` and `bench` it applies to a copy of the game's settings for this command only; only `settings apply`
  changes the game's own.
- `--color auto|always|never`: colour in the errors. `auto` colours only in a terminal; `NO_COLOR` wins.
- Only `mods check` and `mods add` read a file named on their command line: a mod on this PC, by its full path.
  Settings, a profile or a matrix come on the standard input (`--from -`, `settings validate -`, `--matrix-file -`),
  64 KB at most.
- To stop a game or a benchmark, quit the game (Esc during a benchmark), or run `coroq-cli stop` for an agent's job:
  the command ends with code 5.

> [!IMPORTANT]
> The benchmark needs the game prepared (`prepare` or `warmup`) and launched once past its welcome screens.

## Output: text, JSON, table, CSV

- Text by default; `--json` (or `--format json`) gives one JSON object a line (see [What it prints](#what-it-prints-json-json)).
- `--format table` prints a read's items as aligned columns (one column a key, long cells cut at 48 characters), then
  its result line; `--format csv` prints them as CSV (a header line, then one line an item, cells quoted when they
  hold a comma or a quote) and nothing else. Both are for reads only: `list`, `results list`, `sessions list`,
  `profile list`, `settings`, `doctor`, `recommend`, `crash list`, `saves list`, `mods list`, `mods check`, `mods status`, `shaders status`; a job
  or a change refuses them (code 2).
- `--quiet` (`-q`) leaves out the progress, start and warning lines: in text, only the result and the errors stay; in
  JSON, only the `progress` lines go.
- `coroq-cli completion powershell|bash|zsh` prints a tab-completion script: the commands, their subcommands and options,
  the clients of `coroq-cli mcp`.

  ```powershell
  coroq-cli completion powershell | Out-String | Invoke-Expression
  ```

## While a game runs

`coroq-cli live` reads the figures the engine's F9 panel computes, from a file the engine writes about once a second while
the launcher runs it (`%APPDATA%\Indica\live\live.json`; nothing listens on the network). It answers only while
that game runs: otherwise code 3, `game_not_running`.

`live` line: `running`, `game`, `fps`, `displayed_fps` (pictures shown, frame generation included),
`rendered_fps` (frames the game renders), `frame_ms`, `low1_fps` (the 1% low, in the same unit as `fps`),
`cpu_ms`, `gpu_ms`, `gpu_busy_percent`, `limited_by` (`cpu`, `gpu`, `vram`, `memory`, `display` or
`unknown`), `vram_used_mb`, `vram_budget_mb`, `ram_private_mb`, `shaders` (`state` `idle` or `compiling`,
`pending`, `compiled`), `upscaler` (`name`, `mode`, render and output sizes, `frame_generation`, `chain`),
`console`, `age_ms` (how old the figures are). A value the engine does not know is `null`. `--watch` prints a line
every `--interval` seconds (1 by default) until the game ends or `--count` lines.

## This PC, crashes and logs

- `doctor` gives one `check` line a check: `id`, `label`, `status` (`ok`, `warn`, `fail`, `unknown`), `value`, `fix`
  (what to do, when there is something to do). The checks are those of Settings › This PC: the card (Direct3D 12,
  Shader Model 6.6, mesh shaders, DXR, video memory), Resizable BAR (with the firmware's steps for this board), the
  driver and its age, the memory, whether it runs below its rated speed (XMP/EXPO) and whether it runs in single
  channel, the paging file, the disks of the
  games and the cache (a hard disk is said), the free space, the graphics driver's timeout (TDR), hardware-accelerated
  GPU scheduling, Windows Game Mode, memory integrity (core isolation), the power plan, Windows' power mode and the battery, the main screen's refresh rate and,
  with two graphics cards, the one it is plugged into, programs known to
  conflict (key remappers, overlays), the processor's instructions, the game's GDK files and version, Common Controls 6. The
  result counts them (`ok`, `warn`, `fail`, `unknown`, `verdict`).
- `crash list` gives one `crash` line a report, newest first (20 by default): `id`, `at`, `game` (when a session of the
  library matches), `cause`, `module` (the faulting module), `summary`, `rule` (a known cause: `amd-compiler`,
  `rtss-frame-generation`, `frame-generation`, `overlay`, `instruction`, `direct3d`, `driver`), `frozen`. `crash show <id>`
  adds `exit` (the exception code), `offset`, `engine`, `hints`, `steps` (the known fix) and `report` (the report's first
  200 lines).
- `logs` gives `source`, `file`, `lines` (the last `--tail` lines), `truncated`, `exists`.
- Every path is masked: the Indica folder as `%COROQ%`, the profile as `%USERPROFILE%`; the user's and the PC's
  names are taken out.

## Changes: settings, saves, mods, shaders, keys

Each change is planned first, then shown with its question: in the terminal window the command was typed in, or in
Indica's consent dialog (refusing is the default; no answer in the time the player chose, 120 s by default, is a refusal,
code 7). It is then done exactly as shown: if what it would change moved after the question (the game's settings file,
the snapshot, the list of mods), nothing is done (code 7, `consent_refused`). A change that cannot run is refused before
any question. The question goes to the standard error: the output holds only what the command prints, as JSON lines with
`--json`.

| Command | Refused before the question | Backup | Result |
| --- | --- | --- | --- |
| `settings set <game> k=v...` | for an agent, an engine runs (`engine_running`); a key not in the catalogue; a value not offered or a constraint broken (`value_not_offered`); an engine variable (`forbidden_variable`); the file held by another program | the game's `graphics.json` in `agent\backups\<game>\<id>.json` (`settings restore <game> --backup <id>` puts it back) | `mode: "set"`, `game`, `changed`, `backup`, `imposed` (keys a variable overrides for now), `next_start` (keys the game under way takes at its next start), `not_offered` (values this card does not take) |
| `settings reset <game>` | for an agent, an engine runs; Indica has not read this PC yet | the same | `mode: "reset"`, `game`, `changed` (the advised values), `backup` |
| `recommend <game> --apply` | for an agent, an engine runs; nothing to change (code 0, `changes: 0`, no question) | the same | `mode: "apply"`, `changed`, `skipped` (the launcher's own choices, console and budgets, left while its window is open), `backup` |
| `saves snapshot <game>` | an engine runs; no saves yet | — | `mode: "snapshot"`, `id` |
| `saves restore <game> <id>` | an engine runs; no such snapshot (code 3); a damaged one | the current saves, as a snapshot `beforeRestore` | `mode: "restore"`, `restored`, `backup` |
| `mods add <path>` | not a full path of this PC (code 2, `bad_id`); nothing there (code 3); a network drive, or a link on the way (`outside_root`); an archive, a file from a game's folder, the name of one of Indica's own libraries, a file the game cannot load, a loader Indica does not have, a different file of that name without `--replace` (code 6); the window is open; an engine runs; already there and on (code 0, no question) | the file it replaces, in `mods\removed` | `mode: "add"`, `action`, `name`, `to`, `files`, `replaces`, `needs`, `set_aside` |
| `mods enable\|disable <name>` | no such mod (code 3); an `.asi` that ScriptHook or another loader has to start, or a file the game cannot load (code 6); the launcher's window is open (`window_busy`: it keeps the list); an engine runs; already so (code 0, no question) | — | `name`, `enabled` |
| `shaders clear <game>` | the window is open; an engine runs | — | `mode: "clear"`, `console`, `cleared_mb` |
| `controls import -` | not the keys' sections (`keys`, `keys.*`, `pad`, `mouse`, `sticks`, `on_foot`, `steering`, `dualsense`, `prompts`); for an agent, an engine runs | every key file in `agent\backups\controls\<date>\` | `status`, `files`, `entries`, `backup` |
| `stop-game` | no game runs (`game_not_running`); for an agent, a program in full screen (`player_busy_fullscreen`: the player is playing) | — | `game`, `status` (`stopped`, or `asked` if it has not ended within 40 s) |

The settings and the keys are the same files the launcher's pages and the game's F10 menu read and write: a game under
way takes them within a second, as if they were changed there, and the open page shows them. A reset keeps the console,
the monitor, the sound device and the language, as the button of the page does.

`recommend` without `--apply` gives one `change` line a change: `key` (the catalogue's name), `from`, `to`, `reason`
(`vram`, `ram`, `rebar`, `nvidia`, `family`, `laptop`, `measured`, `estimated`, `unmeasured`, `display`),
`why` (the reason in words), `proposal` (a lighter choice offered on small cards, never applied by `--apply`),
`launcher` (a choice of the launcher's, not of `graphics.json`). `vram` gives `estimate_mb`, `budget_mb` (88 % of the
card, or the limit you chose for it when that is lower), `card_mb`, `fits`, `verdict` (`fits`, `tight`, `over`),
`headroom_mb`, `parts` (what weighs: the console, the output, ray reconstruction, frame generation...), `flagged`,
`below_minimum`, `console`, `output`, `settings` (the `--set` values tried).

## Mods: check, add, status

```powershell
coroq-cli mods check "%USERPROFILE%\Downloads\My mod"
coroq-cli mods add "C:\Mods\light.dll" --dry-run
```

Give the full path: it starts with a drive letter, or with `%USERPROFILE%`, `%APPDATA%` or `%LOCALAPPDATA%`, which Indica
reads itself. For what each kind of mod is, see [Mods](mods.md).

`mods check` runs nothing: it only reads the files. It gives one `mod_file` line for each `.dll` and `.asi`:

| Key | Value |
| --- | --- |
| `file`, `version`, `bytes` | the file, its version and its size |
| `kind` | `mod`; `script` (an `.asi` Indica loads); `hook` (a script hook); `plugin` (an `.asi` its loader has to start); `not_64_bit`, `not_a_library` (the game cannot load it) |
| `loads` | whether Indica can load it itself |
| `entry` | a script hook's entry point |
| `loader`, `loader_installed` | ViceHook or ScriptHook when it is made for one, and whether that one is among Indica's script hooks |
| `place`, `folder` | where it goes: `mods` (the mods folder), `own_folder` (it stays where it is), `loader` (its loader's folder), `none` (`mods add` would not take it) |
| `needs` | the libraries it asks for that are not on this PC |
| `windows_name` | it has the name of a Windows library: it was made to sit beside a game |
| `draws` | the signs that it draws over the game |
| `in_mods_folder`, `enabled` | whether a mod of that name is in the mods folder, and on |
| `say` | all this in a few words |

The result counts the script hooks and the other files of the folder, and names the programs found there (`programs`).
A folder is read down to 4 levels, 400 files and 512 MB; `cut` says when there was more.

`mods add` chooses what to do from the file:

| `action` | What it does |
| --- | --- |
| `copy` | a mod: copied into the mods folder and turned on |
| `use` | a script hook: used where it is, and turned on |
| `copy_folder` | a folder that holds one script hook: copied whole into the mods folder, its script hook turned on |
| `plugin` | an `.asi` made for a loader of the mods folder: copied where that loader reads it |
| `enable` | the same file is there but off: turned on |
| `none` | nothing to do |

It downloads nothing, opens no archive, and writes only in the mods folder and in Indica's settings. It takes nothing from
a game's folder, and nothing that carries the name of one of Indica's own libraries. It never replaces a different file
without `--replace`; the earlier one then goes to `mods\removed`, and the **Mods** tab can put it back (a loader's mod
comes back to the mods folder: move it to the loader's folder yourself). `--dry-run` gives the same line, with `blocked`
(`window_busy`, `engine_running`) when it could not be done now. Here, `needs` names the libraries that would be missing
where the mod goes: only the file you name is copied, not the ones beside it.

`mods status` reads the last session's log: one `mod_state` line per mod, with `state` (`loaded`, `left_to_loader`,
`failed`, `conflict`, `not_in_last_start`, `off`, and `unknown` when the log of a long session no longer holds its start),
`why`, `needs`, and `said`, the log's own words. Its result gives `last_start`, `running` and `session_log`: when that is
false, **Session log** is off in Settings › Privacy, and what the lines say comes from an earlier start.

## Offline release notes

```powershell
coroq-cli changelog
coroq-cli changelog 1.2.7 --lang fr --json
coroq-cli changelog --help --lang en
```

`changelog` reads the notes shipped beside `Indica.exe` (`changelog.json`), or the copy in the data folder when it holds a
newer release. It looks for the exact installed version. If that version is absent, it returns the first release in the
notes (newest first). An explicit version must match exactly. Use `X.Y.Z` or `X.Y.Z-test.N` without a leading `v`.
The command checks the format and channel again on each read. It never downloads notes or writes the copy.
An agent-origin request passes the usual read checks, including the session requirement. The command is available
only on the CLI. The [MCP guide](mcp.md) lists the tools and resources available to agents.

Notes use the launcher's language unless you pass `--lang` with `en`, `fr`, `es`, `de`, `it`, `pt-BR` or `ru`.
Missing translations fall back to English, then to the first available translation. The text starts with the returned
version, date and actual language, followed by nonempty sections. The help is available in English and French.

`--json` emits a `changelog` event with `schema`, `command`, `version`, `date` (YYYY-MM-DD or null), `language`
(`und` for an unrecognized tag) and `groups`. Each of `new`, `improved`, `fixed` and `known` is an array of up to
40 entries of at most 400 characters each. Links are masked and lines containing path separators are omitted.
The final `result` event repeats the returned version. No highlights or images are included.

Profile access failures return 1. Invalid arguments return 2. No notes at all, an absent release or no usable notes
returns 3 (`not_found`).
A copy that is malformed, of another channel, oversized or a link is set aside for the shipped notes. Without shipped
notes, it returns 6 without notes (`too_large`, `outside_root`), and so does an invalid version (`bad_id`).
Set `COROQ_CLI_CHANGELOG=0` to remove the command from the list, help and schema and reject it as unknown.
It is enabled by default.

## Exit codes

The numbers do not change: scripts that read them keep working. Each one has a family, the first word of the error
codes it ends with.

| Code | Family | Meaning |
| --- | --- | --- |
| 0 | | done |
| 1 | `failed` | failed (the game crashed, a run failed, a sweep's game failed); the error code names what failed, such as `start.not-started` or `prepare.failed` |
| 2 | `usage` | wrong arguments, an unknown profile, a benchmark route this package does not have (`COROQ_BENCH_ROUTE`), or a `COROQ_PROFILE_DIR` that is not the full path of a folder: the usual profile is not opened in its place |
| 3 | `missing` | game, run, capture, profile, crash report, snapshot, mod or release notes not found; no game runs (`live`, `stop-game`) |
| 4 | `busy` | busy: an engine runs, the launcher's window is busy, the player is in full screen, or the PC is busy elsewhere |
| 5 | `stopped` | interrupted (shaders paused, a run or sweep stopped, `stop`, a start from Steam, the job's bounds) |
| 6 | `refused` | refused (the benchmark cannot run here, a profile refused, a sweep that cannot tell anything, agents off) |
| 7 | `consent` | consent missing or refused (the player's dialog, or "See the screenshots" off) |
| 8 | `quota` | no longer given: results stay on this PC |

The engine, `native\coroq-engine.exe`, keeps its own numbers: 1 `start`, 2 `host`, 3 `crash`, 4 `gpu`, 5 `hang`,
6 `memory`, 7 to 9 `prepare`, and 1313817424 (`0x4E4F4350`) `host` when the processor lacks the instructions it needs.
`coroq-cli play` ends with 1 when the engine stops on an error, and its error code names the engine's family
(`gpu.device-lost` for 4, for instance); `coroq-cli launch` also ends with 1 and gives the engine's own number as `exit`
in its result.

`COROQ_PROFILE_DIR` gives the launcher, `coroq-cli` and Indica Setup another folder than the usual profile, for tests. It takes
the full path of a folder; anything else is refused. The engine started by hand does not use this folder: it reads and writes
the usual profile.

## Errors and reasons

An error names a code, `family.motif`, in lower case with hyphens. A code never changes once published.

```text
error[missing.run]: No such run: run:20261209-120000 (see "results list")
  fix    Run coroq-cli results list for the ids.
  more   coroq-cli explain missing.run
exit 3 (missing)
```

- The first line says what happened. `where` names the file or folder at fault, when there is one.
- `fix` is the gesture that repairs it; `more` is a command to copy.
- The last line, the exit code and its family, shows only in a terminal. In a log, the first lines suffice.
- Colours follow the terminal: `error` and the code in red, the labels in cyan, the command in bold, the exit line
  dimmed. `--color never`, or the `NO_COLOR` variable, turns them off; without a terminal there are none.

`coroq-cli explain <code>` says what a code means and how to repair it; `coroq-cli explain` lists every code with its exit
number, and `coroq-cli schema --json` gives them as `error_codes` and `exit_families`.

With `--json`, an error is one line: `{"event":"error","message":"...","reason_id":"...","error_code":"..."}`
(`reason_id` only when the refusal has one). An agent reads the `reason_id` or the `error_code`, never the message.
The list of `reason_id` values is closed:

| reason_id | When |
| --- | --- |
| `agent_disabled` | AI agents are off (Settings › AI agents): every job and every read with `--origin agent`, the schema aside. |
| `agent_unavailable` | AI agents are closed on this PC (`COROQ_MCP=0`). |
| `consent_refused` | The player refused, or did not allow agents to see the captures. |
| `consent_timeout` | No answer in time (120 s by default; the player chooses 60 to 300 s): a refusal. |
| `on_battery` | The PC runs on its battery. |
| `player_busy_fullscreen` | A program is in full screen (a game, a presentation). |
| `session_locked` | The Windows session is locked, or has no screen to ask on. |
| `pc_busy` | The processor is more than 15 % busy elsewhere. |
| `window_busy` | The launcher's window is busy with a game or a benchmark: it does not step aside. |
| `prep_running` | Shaders are being prepared: wait with `status <game> --wait-prep`. |
| `engine_running` | An engine runs. |
| `prep_incomplete` | The game's shaders are not all prepared: an agent's benchmark waits for them. |
| `first_screens` | No longer given: the benchmark starts a new game by itself, past the welcome screens (`status` says `true`). |
| `value_not_offered` | A value this PC or package does not offer (DLSS without an NVIDIA card, for instance). |
| `forbidden_variable` | An engine variable was given: none is offered to an agent. |
| `heavy_instrumentation` | A heavy instrumentation variable is set in the environment: it would measure itself. |
| `budget_exceeded` | The job would pass, or passed, its bounds (24 games, 90 min, or the player's lower ones). |
| `player_wants_to_play` | The player started a game from Steam: the job gave way. |
| `quota_local` | No longer given: results stay on this PC. |
| `quota_server` | No longer given: results stay on this PC. |
| `intake_refused` | No longer given: results stay on this PC. |
| `intake_not_ready` | No longer given: results stay on this PC. |
| `not_found` | No such run, capture, profile, session, game, benchmark route or cached release notes. |
| `bad_id` | Not an id of its kind. |
| `outside_root` | A path outside the Indica folder, or through a link. |
| `too_large` | A file over its cap (results 2 MB, an image 16 MB, an input 64 KB, a changelog 2 MB). |
| `not_comparable` | Two runs of another route, save, version, driver, console or output. |
| `no_job` | No agent job under way. |
| `profile_changes_disabled` | `COROQ_CLI_PROFILE_CHANGES=0`: profile and settings changes refused before any question. |
| `output_disabled` | `COROQ_CLI_BENCH_OUTPUT=0`: `bench` and `launch --profile` refused. |
| `job_store_unavailable` | The job's folder could not be reserved in `agent\jobs` (30 jobs under way or a folder refused). |
| `permission_off` | The player turned this kind of request off for AI agents (Settings › AI agents, What agents may do). |
| `game_not_running` | `live` or `stop-game` while no game runs. |
| `not_for_agents` | A command for the player only (`open`), given by an agent. |

## What it prints: JSON (`--json`)

One JSON object a line on standard output, each with an `"event"`, the last one `result` (or `error`):
`start`, `progress`, `reading` and `read` (prepare and warmup: the hidden pass begins, then ends with its `status`
`done`, `paused` or `failed`, `seconds`, `pipelines`, the engine's `exit`), `started`, `step` (a sweep's game),
`game` (a matrix's game, and `list`'s games), `plan` (a matrix), `job` (an agent's job: its `job_id`), `warning`,
`notice` (the launcher's own message, in its language), `setting` (settings), `config`, `status`, `schema`, `changelog`, `run`
(results list), `session`, `shot`, `profile`, `live`, `change` (recommend), `check` (doctor), `crash`, `save`, `mod`,
`mod_file` (mods check), `mod_state` (mods status), `shaders`, `result`, `error`. `start` and `result` carry `"schema": 1`: within it,
fields are added, never renamed, removed or given another meaning. `coroq-cli schema --json` lists every line's keys.
Without `--json`, errors go to standard error. Redirected (a pipe, a file), both are UTF-8 without a byte-order mark.

**bench** result: `schema`, `command` (`"bench"`), `mode` (`"run"`), `game`, `console`, `profile`, `status`
(`complete`, `incomplete`, `failed`, `not_run`), `failure`, `failure_cause`, `failure_code` (the benchmark's stable code: `scenario_error`
when it stopped the flight itself, `camera_not_on_route` included, `startup_timeout`, `scenario_timeout`, `frames_stalled`,
`game_exited`, `hook_not_loaded`…), `folder`, `route`, `warmup_pass`, `zones`
(one object a zone: `zone`, `part`, then the figures), `overall` (the figures of all the zones measured).

Figures: `fps` (frames the game itself renders a second; those of Indica Flow and frame generation left out), `low1` (its 1% low),
`p50`, `p95`, `p99` (frame time, ms), `over100` (frames over 100 ms), `worst` (ms), `samples`, `displayed` (pictures
shown a second with frame generation or Indica Flow, else null), `rendered_fps` and `rendered_low_1pct_fps` (the game's frames and
those of Indica Flow together, as the window shows them; without Indica Flow, the same as `fps` and `low1`). They are the
benchmark's own statistics.

## The settings the command line knows

`settings` lists the settings of the launcher's game pages that are kept in the game's `graphics.json`, under the names
the pages give them. A key is the catalogue's (`upscaler_mode`, `gamma`) or, for the settings that came since, their
place in the file (`display.shape`, `audio.volume`, `rain_fix`). Each line gives `choices` (its values) or `range` (its
smallest and largest number), `default`, `applies` (`now`, `reset` after a short pause, `start` at the next start),
`scope` (`graphics`, `title` for the title's own settings, `engine` for those that came since) and `agent` (`bench`: a
benchmark can vary it; `set`: changed, and varied only by `--sweep`, for the F10 switches; `no`: nothing in the game
reads it).

- `key=default` leaves a setting to Indica, as its reset button does. `settings get` answers `default` for a setting
  nobody chose, and lists apart the values of the file it cannot read (`refused`). `rr_model` has a value named
  `default`: `rr_model=auto` is the one that puts it back.
- `true` and `false` are taken for `on` and `off`, `fullscreen` for `display.mode=borderless`; `display.width` and
  `display.height` go together.
- The language, the monitor and the sound device are chosen in the launcher's window. The keys, the controllers and the
  F9 panel are kept in `overlay.toml`; `controls export` and `controls import` read and write the keys' sections.
  In `keys`, `"layout": "pc"` is the PC standard layout; without it, a key not listed is that of Action game.

## Sweep: which settings change performance

`bench <game> --sweep <setting>` measures each value of one setting (`settings` lists them; `--values` keeps some,
`default` being the game's own). It takes the settings whose `agent` is `bench` and the F10 switches that have words,
such as `middle_image` (Indica Flow):

1. The reference is the game's settings, or the profile's. Its own value is not swept: the reference measures it.
2. The games, in order: the reference, each value, the reference again (`--reference-runs 3` to `5` adds runs of it,
   spread between the values; `--reference-runs 1` runs it once, first: the changes come without a verdict). Each
   game is a new start of the game: it starts cold, flies the zones (1 and 2 unless `--zones` says otherwise), with only
   that setting changed in its own copy of the settings. Unlike the window's "GPU test" and "CPU test", a sweep
   changes none of your other settings: Indica Flow stays as you have it.
3. The **noise** is measured, never assumed: the reference's spread over its complete runs, (max − min) / mean for
   `fps`, `low1` and the two rendered figures, max − min for `over100`. It needs two complete runs of the reference;
   with fewer, every verdict is `unknown`.
4. Each value's change from the reference's mean gives its `verdict`: `no_measurable_effect` when every change stays
   within the noise, `effect` when one goes beyond, `unknown` when its run or the noise is missing, `skipped` (with
   `reason`) when the engine would not take that value here, `not_run` when the sweep stopped before it.
5. `possibly_placebo` is true when every value measured is `no_measurable_effect`, false when one has an effect, null
   otherwise. Only performance is measured: compare pictures before calling a setting a placebo.

With `middle_image`, a value whose run drew no frame of Indica Flow says so (`reason`): the figures then measure
nothing of it.

A sweep is refused (code 6) when the setting cannot apply under the reference (for instance `upscaler_mode` without
DLSS, FSR or XeSS: give a `--profile` with one), or is imposed by an environment variable. A switch is swept only by a
command typed by a person, without `--dry-run`. Each game loads in about a minute
and a half: a sweep of three values (five games) takes about twenty minutes.

Result: `schema`, `command`, `mode` (`"sweep"`), `game`, `console`, `profile`, `setting`, `folder`, `zones`, `status`
(`done`, `interrupted`, `failed`), `reference` (`value`, `runs`, `complete`, `fps`, `low1`, `over100`, `noise`:
`fps_pct`, `low1_pct`, `over100`, `rendered_fps_pct`, `rendered_low_1pct_pct`; then `rendered_fps`,
`rendered_low_1pct_fps`), `values` (one object a value: `value`, `status`, `fps`, `low1`, `over100`, `displayed`,
`fps_pct`, `low1_pct`, `over100_delta`, `verdict`, `reason`, `folder`, `rendered_fps`, `rendered_low_1pct_fps`,
`rendered_fps_pct`, `rendered_low_1pct_pct`), `possibly_placebo`. Each `step` line has `step`, `steps`, `reference`,
`value` and the run's fields of a bench result. With Indica Flow, the text gives the frames rendered, their 1% low and
how many of them are the game's own.

## Matrix: several settings in one job

`bench <game>` with `--set`, `--matrix` or `--matrix-file` plans a job of several games:

- **The base** is the game's settings (or the profile's), with each `--set key=value`. **The factors** are the
  settings whose values change: `--matrix "upscaler=dlss,fsr;upscaler_mode=quality,performance"`, or a JSON object
  (`{"upscaler":["dlss","fsr"]}`, or `{"factors":{...},"set":{...}}`). Keys are the catalogue's (graphics.json's own
  names are taken too: `dlss_mode`, `sharpen`); no engine variable is ever taken (`forbidden_variable`). A setting whose
  `agent` is `set` in the catalogue is not one a matrix varies: change it with `settings set`, then measure.
- **The constraints** are data (`settings --json`, `schema --json`, "requires"): `upscaler_mode` and
  `upscaler_sharpening` need DLSS, FSR or XeSS (the automatic choice counts); `render_scale` needs the custom upscaler mode; `frame_generator` needs frame
  generation; `reflex=off` is impossible with frame generation; `taa=0` is held at 1 under DLSS, FSR or XeSS. A combination
  that breaks one, or that this PC does not offer, is skipped with its reason.
- `--strategy oat` (the default) changes one setting at a time from the base; `grid` plays every combination
  (bounded).
- `--order interleaved` (the default) plays the combinations in the order given; `random` shuffles them with a seed
  (`--seed N`, noted in the plan). Either way a **reference** (the base) opens the job, comes back after every four
  values and closes it: the noise and the drift are measured, never assumed. `--repeat N` plays each combination N
  times.
- `--throwaway auto|on|off`: the first game after its shaders were prepared, or after a driver or an engine change, runs about 3 % slower.
  An agent's job always begins with a throwaway game, flown and never measured nor sent (it counts in the bounds). A
  player's script plays one with `auto` when the game's counter says so; with `off` its first run is marked
  `first_after_prep` and kept out of every comparison.
- `--shots default|all|off`: the captures (12 at most, as the engine takes them).
- `--dry-run` prints the plan (`plan` line: the games, what each changes, the skipped ones, `estimated_s`, about 4
  minutes a game) and plays nothing.
- **Bounds**: 24 games and 90 minutes at most a job (the player may lower both; `--max-games` lowers them for one
  job), the throwaway and the references counted. A plan over them is refused (`budget_exceeded`); a game whose end
  would pass them does not start; the job stops at the bound itself, a game under way ended as Esc ends it (code 5,
  `budget_exceeded`). A matrix may play the planned games and at most 2 replays of a measure the driver spoiled, within
  the player's cap; the consent dialog shows both numbers. A direct `--sweep` of more than 24 games is refused
  (`budget_exceeded`): narrow `--values`.
- **Resume**: `--resume sweep:<folder>` plays the games of a matrix not yet complete, on its own zones and console. It
  is a new job: an agent's asks the player again. With another route, other zones or another console it is refused
  (`not_comparable`).
- A game whose driver took more than 0.5 core during its flights (`driver_busy`) is played again once, within the
  bounds: the second run counts, the first one's figures stay in `replaced`. A game that waits for the player in the game (`needs_player`) is said, and stopped at the bounds.
- **Comparability**: each game's key is the route and its track, the save, the launcher's and the engine's versions,
  the card's driver, the console, the output and the measure's mode. A game of another key gets `unknown`
  (`not comparable`), never a verdict.
- **Drift**: when the references all move one way by more than twice their usual step, the PC changed while the job
  ran: every verdict is `unknown` with `reason: drift`.
- An agent's job measures without the panels (pure measure) and marks every run `origin: agent`, `automated: true`.

Result (`mode: "matrix"`): `schema`, `command`, `mode`, `game`, `console`, `profile`, `origin`, `automated`, `job_id`,
`id`, `folder`, `status`, `reason`, `games_played`, `reference` (its runs, figures and `noise`), `drift` (`fps_pct`,
`step_pct`, `monotonic`, `beyond_noise`, `references`), `comparable`, `values` (one object a combination: `changes`,
`runs`, `status`, the figures, `fps_pct`, `low1_pct`, `over100_delta`, `verdict`, `reason`, `ids`),
`possibly_placebo`, `replaced` (each game played twice: `index`, `reason` and the figures that do not count). The matrix's folder holds `matrix.json` (the plan and each game's measure, written after each game),
and a folder a game, `step-<n>\`.

## Results

- `results list` gives every run, newest first, with its id, status, figures, `zones` (each zone flown: `zone`, `fps`,
  `low1`, `over100`, `worst`; for the whole run, `rendered_fps` and `rendered_low_1pct_fps` too) and **marks**: `origin` (`window`,
  `cli` or `agent`), `automated` (a command line's run always is),
  `sweep` and `step`, `job_id`, `throwaway`, `first_after_prep`, `prep_incomplete`, `driver_busy`, `pc_busy`,
  `env_overrides`, `sendable`.
- `results show <id>` gives `results.json` (its summary; `--detail full`: all of it), the settings applied
  (`bench-settings.json`; with `diagnostics: on` when the card's diagnostics ran, `own_shaders: off` when Indica's shaders
  were paused after a lost card, and `variables`, the `COROQ_` ones set by hand), the marks, `pipelines.jsonl` counted (its first lines with `--detail full`), the number of
  captures and the run's files. Paths are masked (`%COROQ%`, `%USERPROFILE%`); a file over 2 MB is refused
  (`too_large`).
- `results frames <id>` reads the run's `frames.csv`: the frame times in slices of `--step-ms` (least, mean, most),
  a histogram, every stutter over 50 and 100 ms with its zone and phase, the card's clocks (`gpu-clocks.csv`) and the
  probe's lines (`probe.csv`) on the same clock (seconds from the first measured flight). `--zone` keeps one zone;
  `--limit N [--offset N]` pages the frames themselves (`next_offset`).
- `results compare <a> <b>` refuses two runs that are not comparable (code 6, `not_comparable`); otherwise it gives the
  changes and a verdict only beyond the known spread of two identical runs (1 % warm, 3 % cold). A sweep's or a
  matrix's own references measure the noise better. `differences` lists the settings that differ; `settings_known` is
  `false` when one of the two was made by a version that did not note them all.
- `sessions list|show` reads `sessions\<name>\session-results.json`.

## Captures

- `shots list <id>` lists the run's captures (`shots\shots.json`): `name` (`zone<Z>-<hh>h-q<K>`), `zone`, `pass`,
  `checkpoint`, `hour`, size.
- `shots get <id> <name> [--max-width 1280] [--crop x,y,w,h] [--inline]` writes a copy into `agent\view\` (1568 pixels
  wide at most; the crop is in the original's pixels, 1920 wide) and says its file name; with `--inline`, the copy comes
  in the answer (`data`, base64) and nothing is written.
- `shots pair <a> <b>` matches two runs' captures by zone, hour and point.
- `shots get` and `shots pair` work only when the player turned on "See the screenshots", whatever runs the
  command (code 7 otherwise).

Every file the command line reads or writes stays in the launcher's folder (`benchmarks`, `sessions`, `games`,
`presets`, `agent`, `cli`): a path through a link, a junction, a share or a device, or with a part `..`, is refused
(`outside_root`) before anything is opened. A file is opened as itself, never through a link, and its final path, as
Windows resolves it, must be the one asked; a file with another name for its data (a hard link) is neither read nor
written; the folders written into are held open until the writing ends. An Indica folder that is itself a link has
no root: everything is refused.

Three switches, on by default: `COROQ_CLI_CREATE_DIRS=0` makes no folder, `COROQ_CLI_PROFILE_CHANGES=0` refuses
`profile save`, `profile delete`, `settings apply`, `settings restore`, `settings set` and `settings reset` before any
question, and
`COROQ_CLI_BENCH_OUTPUT=0` refuses `bench` and `launch --profile`.

## AI agents

The MCP server passes the hidden `--origin agent` and its session's own `--owner`. Then:

- AI agents are on by default (Settings › AI agents, Allow AI agents; an older install that never chose is on too, a
  player who turned them off stays off; `COROQ_MCP=0` closes them): off, every command but `schema` and `version` is
  refused (`agent_disabled`), nothing read and nothing written.
- What agents may do, by family, each on by default but the captures: reads, settings changes (and keys), preparing
  shaders (and clearing the cache), benchmarks, starting and stopping the game, saves, mods, captures shown to the
  agent. A family turned off is refused before any question (`permission_off`). "Read without asking each time" (on by
  default): off, every read of an agent asks the player first, as a change does.
- A session sees and stops its own jobs only: `status --job <id> [--cursor N] [--wait S]` (the job's state and its
  events after the cursor, waited for up to S seconds), `stop --job <id>`. The player's own `coroq-cli stop` stops
  whatever job runs.
- Every job (a benchmark, shaders to prepare, `launch`, `settings apply`, `settings restore`), every change of the list
  above and every profile saved or deleted asks the player first in Indica's own dialog: the game, the settings
  changed (a profile's own, as shown, is what goes in), the games and minutes, and that the game takes the screen.
  Refuse is the default; no answer in the time the player chose (120 s by default, 60 to 300 s) is a refusal (code 7).
- `launch` is offered to an agent as a job (the player allows it; the game is the player's to play): its job lasts
  until the game ends, without the minutes' bound; `stop --job` ends it as Esc then Quit.
- Refused without a question: on battery, a program in full screen, the session locked, the processor more than 15 %
  busy elsewhere, a heavy instrumentation variable in the environment.
- The engine's process never inherits the engine's own variables, the benchmark's, the .NET runtime's profilers or
  the compatibility layer.
- An idle launcher window steps aside (`agent\agent-run.request`, 20 s at most) and opens again on its page at the end; one
  busy with a game or a benchmark refuses (`window_busy`), one preparing refuses (`prep_running`).
- During the job a banner says the step, the minutes left and offers Stop (hidden while a flight is measured).
  Opening Indica asks whether to stop the job; a start from Steam stops it (`player_wants_to_play`).
- Every agent command is written in `agent\audit.jsonl`: the command, its arguments in short (option names, ids,
  numbers, setting keys and offered values; any other word as `<text>`), the consent's answer, the exit code, the time it took. Settings › AI agents shows it.

## Files

Results stay in the launcher's folder, `%APPDATA%\Indica\benchmarks\`: a run in `<date>\` (its `results.json`, as
the window's, its `frames.csv`, `cli-marks.json` for a command line's run), a sweep in `<date>-sweep\` (`sweep.json`,
and a folder a game, `step-<n>\`), a matrix in `<date>-sweep\` too (`matrix.json`). The agents' own folder is
`%APPDATA%\Indica\agent\`: `profiles\`, `backups\` (a game's settings, `controls\` for the keys), `view\`, `jobs\` (the
30 newest), `audit.jsonl`; the command line's own work in `cli\`, removed after. The engine's live figures are in
`%APPDATA%\Indica\live\live.json` while a game runs.

## Examples

```powershell
coroq-cli list --json
coroq-cli status 1 --wait-prep --timeout 3600
coroq-cli warmup 1
coroq-cli bench 1 --zones 1,2 --json
coroq-cli bench 1 --sweep reflex --json
coroq-cli bench 1 --sweep middle_image --values off,on
coroq-cli bench 1 --sweep upscaler_mode --values "performance,ultra performance" --profile "4K RT" --reference-runs 3
coroq-cli bench 1 --set upscaler=dlss --matrix "upscaler_mode=quality,balanced,performance" --dry-run --json
coroq-cli results frames run:20261209-120000 --zone 2 --step-ms 250 --json
coroq-cli shots get run:20261209-120000 zone2-12h-q1 --crop 640,360,640,360
coroq-cli live --watch --count 10
coroq-cli recommend 1 --format table
coroq-cli settings set 1 upscaler=dlss upscaler_mode=quality
coroq-cli vram 1 --set frame_generation=2x --json
coroq-cli doctor --format csv > checks.csv
coroq-cli crash list --limit 5
coroq-cli logs --engine --tail 100
coroq-cli saves snapshot 1
coroq-cli mods disable reshade.dll
coroq-cli mods status --format table
coroq-cli controls export --json > keys.json
```

## See also

- [Indica MCP server](mcp.md): the same commands as tools for an AI client.
- [Benchmark and results](benchmark.md): the built-in benchmark in the launcher's window.
- [Indica settings files](settings.md): the keys of `graphics.json`.
