# Indica MCP server

`Docs / Command line / coroq-cli mcp`

Connect an AI client to Indica with `coroq-cli mcp`: what the server does, its tools, and what the player keeps.

**On this page:** [Usage](#usage) · [What it is](#what-it-is) · [Install](#install) · [What the player keeps](#what-the-player-keeps) · [Tools](#tools) · [Long tasks](#long-tasks) · [Images](#images) · [Resources and prompts](#resources-and-prompts) · [Mods with an AI](#mods-with-an-ai) · [Errors](#errors) · [Example session](#example-session)

Français : [mcp.fr.md](mcp.fr.md)

## Usage

```powershell
coroq-cli mcp --install claude-desktop
coroq-cli mcp --print-config cursor
```

| Option | What it does |
| --- | --- |
| no option | Starts the server on standard input and output. The AI client starts it from its configuration. |
| `--print-config <client>` | Prints the client's entry for Indica: its JSON, TOML or YAML, or for Claude Code the command that adds it. |
| `--install <client> [--yes] [--json]` | Writes Indica into the client's own MCP configuration file, after a backup of that file beside it. Asks `Write it? [y/N]` first; `--yes` answers for you. |
| `--uninstall <client> [--yes] [--json]` | Takes Indica out of that file, after a backup; nothing else in it changes. |
| `--clients [--json]` | Each client: whether it can be installed or only printed, its file, whether it is on this PC and whether Indica is in it. |

Clients: `claude-desktop`, `claude-code`, `cursor`, `vscode`, `windsurf`, `codex`, `gemini`, `lmstudio`, `opencode`, `zed`,
`continue`, `generic` (see [Install](#install)).

The server answers in JSON-RPC on standard output (see [What it is](#what-it-is)). A failed tool gives the launcher's
exit code (see [Errors](#errors)).

## What it is

`coroq-cli mcp` starts a local MCP server for an AI client.

- Transport: standard input and output only. One JSON-RPC 2.0 message per line. The server's own log goes to standard
  error.
- No network: the server opens no listener and no socket. A test of the source code forbids it.
- Protocol versions, newest first: `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`. A client that asks for
  another one gets the newest.
- No state of its own. Every tool runs one command of the launcher: `Indica.exe --cli <command> --json --origin
  agent`. The launcher is the `Indica.exe` beside `coroq-cli.exe`, never one found elsewhere.
- The launcher is started with a cleaned environment: `COROQ_*`, `BENCHMARK_*`, `COR_*`, `CORECLR_*`, `DOTNET_*` and
  `__COMPAT_LAYER` are removed.
- The server opens no file. The launcher reads the Indica folder (`%APPDATA%\Indica`), and a mod on this PC when `check_mod` or `install_mod` names it. Ids are checked before any path is made, links are
  refused, and the player's folders are masked in what the AI receives (`%COROQ%`, `%LOCALAPPDATA%`, `%APPDATA%`,
  `%USERPROFILE%`).

The command line behind each tool is documented in [cli.md](cli.md).

## Install

1. AI agents are on by default: Settings › AI agents › Allow AI agents. A player who turned them off stays off; the
   variable `COROQ_MCP=0` closes the page, the server and every agent command (`agent_unavailable`), a choice already
   saved included.
2. In Settings › AI agents, under **AI tools**, each client has its row: **Connect** writes Indica into the client's own
   configuration file once you confirm (a backup of the file is kept beside it, `<file>.indica-<date>.bak`, the three
   newest), **Disconnect** takes it out again, **Copy** copies the entry of a client Indica does not write. Restart the
   client afterwards. The same from a terminal:

   ```powershell
   coroq-cli mcp --clients
   coroq-cli mcp --install cursor
   coroq-cli mcp --uninstall cursor
   coroq-cli mcp --print-config zed
   ```

| Client | `<client>` | File written by `--install` | Entry |
| --- | --- | --- | --- |
| Claude Desktop | `claude-desktop` | `%APPDATA%\Claude\claude_desktop_config.json` | `mcpServers.indica`: `command`, `args` |
| Claude Code | `claude-code` | `%USERPROFILE%\.claude.json` (user scope) | `mcpServers.indica`: `type: "stdio"`, `command`, `args`, `env` |
| Cursor | `cursor` | `%USERPROFILE%\.cursor\mcp.json` | `mcpServers.indica` |
| VS Code (Copilot) | `vscode` | `%APPDATA%\Code\User\mcp.json` | `servers.indica`: `type: "stdio"`, `command`, `args` |
| Windsurf | `windsurf` | `%USERPROFILE%\.codeium\windsurf\mcp_config.json` | `mcpServers.indica` |
| Codex CLI | `codex` | `%CODEX_HOME%\config.toml`, else `%USERPROFILE%\.codex\config.toml` | the `[mcp_servers.indica]` table |
| Gemini CLI | `gemini` | `%USERPROFILE%\.gemini\settings.json` | `mcpServers.indica` |
| LM Studio | `lmstudio` | `%USERPROFILE%\.lmstudio\mcp.json` | `mcpServers.indica` |
| OpenCode | `opencode` | `%USERPROFILE%\.config\opencode\opencode.json` | `mcp.servers.indica`: `type: "local"`, `command` array `[coroq-cli.exe, "mcp"]` |
| Zed | `zed` | none: printed only | `context_servers.indica` (`source: "custom"`), to merge into Zed's `settings.json` |
| Continue | `continue` | none: printed only | a `mcpServers:` YAML block for `config.yaml` |
| Another client | `generic` | none: printed only | `name`, `transport: "stdio"`, `command`, `args` |

- Indica writes a client's file only when the client's own folder exists (otherwise code 3, `missing.client`). It
  changes its own `indica` entry and nothing else; a file that is not plain JSON (comments, trailing commas) is left as
  it is and refused (code 6, `refused.client-config`): add the entry by hand from `--print-config`.
- OpenCode counts as found when `%USERPROFILE%\.config\opencode` exists. Indica writes `opencode.json` there with the
  nested `mcp.servers.indica` entry (`type: "local"`, `command` array), keeping every other key and server in order; a
  backup of an existing plain file stays beside it (`.indica-<date>.bak`, the three newest). An `opencode.json` with
  comments or trailing commas is refused like any JSONC file: edit it by hand or run
  `opencode mcp add indica --global -- "<coroq-cli.exe>" mcp`. If `opencode.jsonc` sits beside `opencode.json`, Indica
  refuses instead of creating a competing file: edit `opencode.jsonc` by hand or use the OpenCode command line. OpenCode
  reloads its configuration when the file changes; restart it if Indica does not appear in its tools list.
- Zed's `settings.json` holds comments and its format for context servers changed in 2025, and Continue's
  configuration is YAML: Indica prints them and never writes them (`refused.print-only`).
- Without `--yes`, `--install` and `--uninstall` ask in the terminal; without a terminal they refuse (code 7,
  `consent.not-confirmed`). Nothing to change (already there, or already gone) asks nothing and writes nothing.
- Claude Code counts as found when `%USERPROFILE%\.claude\` or `.claude.json` exists. A configuration file that is a
  link is refused rather than replaced. Each file keeps its keys in their order.
- A client may give up on a tool before the player has answered: Codex CLI waits 60 s for a tool by default. Add
  `tool_timeout_sec = 330` under `[mcp_servers.indica]` if the player takes longer to answer.
- The path written is that of the `coroq-cli.exe` that ran. With `C:\Program Files\Indica\coroq-cli.exe`:

`claude-desktop`:

```json
{
  "mcpServers": {
    "indica": {
      "args": [
        "mcp"
      ],
      "command": "C:\\Program Files\\Indica\\coroq-cli.exe"
    }
  }
}
```

`claude-code`:

```powershell
claude mcp add indica -- "C:\Program Files\Indica\coroq-cli.exe" mcp
```

`codex`:

```toml
[mcp_servers.indica]
command = "C:\\Program Files\\Indica\\coroq-cli.exe"
args = ["mcp"]
```

`generic`:

```json
{
  "args": [
    "mcp"
  ],
  "command": "C:\\Program Files\\Indica\\coroq-cli.exe",
  "name": "indica",
  "transport": "stdio"
}
```

`opencode`:

```json
{
  "mcp": {
    "servers": {
      "indica": {
        "type": "local",
        "command": [
          "C:\\Program Files\\Indica\\coroq-cli.exe",
          "mcp"
        ]
      }
    }
  }
}
```

Or with the OpenCode command line:

```powershell
opencode mcp add indica --global -- "C:\Program Files\Indica\coroq-cli.exe" mcp
```

## What the player keeps

The guards are in the launcher, not in the AI client. The client's own confirmation never counts.

- On by default, off with the switch. Without Allow AI agents, every job and every read is refused (`agent_disabled`);
  only the schema and the version answer.
- **What agents may do**, family by family (Settings › AI agents): reads; settings changes (the keys included);
  preparing shaders (and clearing the cache); benchmarks; starting and stopping the game; saves; mods; captures shown
  to the agent. All are on by default but the captures. A family turned off is refused before any question
  (`permission_off`, code 6): say so to the player and stop.
- **Read without asking each time** (on by default). Off, every read asks the player too.
- **Time to answer**: 60, 120 (the default), 180 or 300 s.
- Before every job and every change, Indica asks the player in its own dialog: a benchmark, shaders to prepare, starting
  the game, stopping it, a settings change or reset, the advice applied, a restore of the settings, a profile saved,
  replaced or deleted, a copy of the saves or a restore, a mod installed, turned on or turned off, the shader cache cleared, the keys
  imported. The dialog shows the game, the settings changed, the profile with its settings, the copy, the mod, the
  games and minutes, and that the game takes the screen. Refuse is the default. No answer in the time the player chose
  is a refusal (`consent_timeout`, code 7). What happens is what the dialog showed: what changed (or appeared) after the
  question is left as it is (`consent_refused`).
- A backup comes first: the game's settings in `agent\backups\`, the keys in `agent\backups\controls\`, the saves as a
  copy `beforeRestore`.
- Each operation is classed once, in the launcher: a read changes none of the player's data (it writes only in `agent\`:
  its audit line, a capture's copy), and a change never runs as a read.
- Refused without a question: for a job, the PC runs on its battery, a program is in full screen, the Windows session is
  locked, the processor is more than 15 % busy elsewhere, or a heavy instrumentation variable is set in the environment;
  for a change, the session is locked or a program is in full screen (the player is playing: an agent stops its own
  game with `job_stop`).
- Bounds of a job: 24 games and 90 minutes at most, the throwaway game and the references counted. The player can lower
  both in the page (down to 1 game and 10 minutes). In the settings file, `agentGames` and `agentMinutes` at 0 (never
  chosen) mean this default, 24 games and 90 minutes; a value under 10 minutes counts as 10. A game whose end would pass the bounds does not start; the job
  stops at the bound itself, a game under way ended as Esc ends it.
- During the job, a banner shows the step and the minutes left, and offers Stop. Opening Indica asks whether to stop
  the job (Stop and open, Let it finish). A game started from Steam stops the job (`player_wants_to_play`).
- Every agent command is written in `agent\audit.jsonl`: the command, its arguments in short (option names, ids,
  numbers, setting keys and offered values; any other word as `<text>`), the consent's answer, the exit code, the time it took. The page shows the last ones under **Log**.

> [!WARNING]
> Two risks remain.
>
> - An agent that controls the desktop (a computer-use agent, for example) can click the consent dialog itself. The
>   dialog protects against an agent that only talks to the MCP server, not against one that also drives the screen.
> - With **See the screenshots** on, the captures the AI looks at go to the AI's provider.

## Tools

Every input schema is closed (`additionalProperties: false`). The server checks every input against its declaration
before any call: keys known, ids of their pattern, numbers within their bounds, words from their list. An invalid
input returns an error result with code 2 and runs nothing.

Kind: read, write (changes the agent's own files or the game's settings), job (starts a long task, see below).
Consent: the player is asked in Indica.

| Tool | What it does | Kind | Consent |
| --- | --- | --- | --- |
| `get_config` | This PC as the engine needs it: cards, processor, memory, Windows, displays, power; what the engine saw of each game. | read | no |
| `list_games` | The library: number, title, console, shaders' state. | read | no |
| `get_status` | What runs now and each game's shaders, `prep_incomplete`, the welcome screens passed. | read | no |
| `get_settings_reference` | The settings' catalogue: keys, values, default, constraints. | read | no |
| `get_game_settings` | A game's settings in effect, refused values, settings imposed by a variable. | read | no |
| `validate_settings` | Checks settings against the catalogue and its constraints; writes nothing to the game. | read | no |
| `profile_save` | Saves an agent profile (`agent\profiles`, apart from the player's presets). | write | yes |
| `profile_list` | The agent's profiles. | read | no |
| `profile_delete` | Deletes one of the agent's profiles, never a preset of the player's. | write | yes |
| `profile_apply_to_game` | Writes a profile into the game's own settings after a backup. | job | yes |
| `profile_restore_game` | Puts back the settings as they were before the profile (latest backup). | job | yes |
| `prep_start` | Prepares a game's shaders (`essential` or `complete`). | job | yes |
| `bench_plan` | The plan of a benchmark job without playing it: games, skipped combinations with their reason, minutes. A combination the base's own settings make impossible (`taa` 0 with DLSS, FSR or XeSS) is skipped with a reason naming the base's value and the `set` that measures it. | read | no |
| `bench_start` | Starts a benchmark job. | job | yes |
| `job_status` | A job's state, step, code and reason, with its last events. | read | no |
| `job_wait` | Waits for a job's next events, up to 50 s. | read | no |
| `job_stop` | Stops this session's job under way; its game ends as Esc ends it. | write | no |
| `list_results` | The benchmark results, newest first, with their marks and `zones` (each zone flown: `zone`, `fps`, `low1`, `over100`, `worst`). Ids are `run:<yyyyMMdd-HHmmss>[-<suffix>]`, the suffix up to 32 lower-case letters and digits (a window run's 32 hex digits). | read | no |
| `get_result` | A run's results, settings applied, marks, pipelines and captures counted. | read | no |
| `compare_results` | Two runs compared; refused when not comparable; a difference only beyond the known noise. | read | no |
| `get_frames` | A run's frame times by slices, stutters, clocks; frames paged with `offset` and `limit`. Each list holds 500 items at most by default (`most`, 10 to 3000): slices merged into wider ones (`step_ms` says the width), stutters, clocks and probe cut, what was left out counted in `truncated`. | read | no |
| `list_shots` | A run's captures: name, zone, hour, point. | read | no |
| `get_shot` | One capture as an image. | read | see Images |
| `compare_shots` | Two runs' captures paired, as images. | read | see Images |
| `list_sessions` | The measured sessions ("Measure this session"). | read | no |
| `get_session` | A measured session's figures by minute. | read | no |
| `get_live_stats` | While a game runs: displayed and rendered fps, frame time, 1% low, what limits it, VRAM used and budget, shader compilation, upscaler chain (`coroq-cli live`). Code 3 `game_not_running` otherwise. | read | no |
| `launch_game` | Starts a game for the player (a job: follow it with `job_wait`; it ends when the game ends). `profile` optional. | job | yes |
| `stop_game` | Stops the game under way, as Esc then Quit. | write | yes |
| `set_game_settings` | Changes some of a game's settings by the catalogue's keys (`settings: {key: value}`), after a backup. | write | yes |
| `reset_game_settings` | Puts a game's settings back to the advice for this PC, after a backup. | write | yes |
| `get_recommendations` | The settings advised for this PC, each change with its reason (`from`, `to`, `reason`, `why`). | read | no |
| `apply_recommendations` | Writes the advice into the game's settings, after a backup. | write | yes |
| `estimate_vram` | The video memory a game's settings ask for on this card, with `settings` tried on a copy. | read | no |
| `get_pc_checks` | This PC's checks (ReBAR, memory speed and sticks, the driver's timeout, the disks, conflicting software, Game Mode, power plan and mode, refresh rate, driver age, Common Controls, VC++…), each with its fix. | read | no |
| `list_crashes` | The engine's crash reports: cause, faulting module, summary. | read | no |
| `get_crash` | One crash report: cause, faulting module, exception, the known fix, the report's lines (masked). | read | no |
| `get_logs` | The end of `launcher.log` or `engine.log` (`source`, `tail` up to 2000 lines), masked. | read | no |
| `list_saves` | A game's snapshots of the saves. | read | no |
| `snapshot_save` | Takes a snapshot of the saves. | write | yes |
| `restore_save` | Puts a snapshot back, after keeping the current saves as a snapshot. | write | yes |
| `list_mods` | The mods and the script hooks, and whether each is on. | read | no |
| `check_mod` | Reads a mod on this PC, a `.dll`, an `.asi` or an extracted folder, without running it: what it is, the loader it needs, the libraries missing, where it goes, the signs that it draws over the game (`path`). | read | no |
| `install_mod` | Puts that mod in its place and turns it on. With `dry_run` true, the default, it only says what it would do. A different file of the same name is left alone unless `replace` is true. | write | yes, when `dry_run` is false |
| `get_mods_status` | What the last session did with each mod: loaded, or refused and why. | read | no |
| `set_mod_enabled` | Turns a mod on or off (from the next start). | write | yes |
| `shader_cache_status` | Each game's shaders and the cache's size. | read | no |
| `clear_shader_cache` | Empties a game's console shader cache: the next start prepares again. | write | yes |
| `get_bindings` | The keys, by section (`keys`, `pad`, `mouse`…). | read | no |
| `set_bindings` | Writes keys into every key file, after a backup (`bindings: {section: {action: "Key"}}`, 64 KB at most). | write | yes |
| `get_version` | The launcher's version, channel and engine build. | read | no |
| `get_changelog` | A release's offline notes (`version` optional). | read | no |

> [!NOTE]
> - `send_preview` and `send_results` are still listed by the server and always refused: both answer an error of code 2,
>   without `reason_id`. Results stay on this PC.
> - `profile_save` (it may replace a profile), `profile_delete`, `profile_apply_to_game`, `profile_restore_game` and
>   `job_stop`, like every new change that replaces or removes something (the game's settings, the saves, the keys,
>   the cache, the game under way), carry the destructive hint. A change or a read waits for the player's answer: the
>   server gives it 330 s (the longest time to answer, 300 s, and a margin) before it gives up.
> - Every tool has a `title`, the hints `readOnlyHint`, `destructiveHint`, `idempotentHint` and `openWorldHint` (false:
>   nothing leaves the PC), and, but `get_shot` and `compare_shots` (images), an `outputSchema` for its
>   `structuredContent`.
> - A family the player turned off answers code 6 with `reason_id` `permission_off`: never retry it.
> - `check_mod` and `install_mod` take a full path of this PC: it starts with a drive letter, or with `%USERPROFILE%`,
>   `%APPDATA%` or `%LOCALAPPDATA%`. Nothing is downloaded, no archive is opened, and nothing of the mod is run.
> - `job_stop` declares a required `job_id`. The server runs the launcher's `stop --job`: only that job, and only when
>   this session started it. `job_status` and `job_wait` read a job of this session only (`not_found` otherwise).
> - The server itself reads and writes no file: every answer comes from the launcher, settings go on its standard input,
>   captures come inline. Each server has its own session token, given with every command.

## Long tasks

A job runs in the launcher, not in the server: it goes on if the client closes, within its bounds.

1. `bench_start`, `prep_start`, `launch_game`, `profile_apply_to_game` or `profile_restore_game` starts the launcher command with a
   job id (`job:<date>-<time>-<hex>`) and waits at most 45 s for the answer of the player, the window stepping aside
   and the first game. It returns `{job_id, state, plan, eta_s}`: `plan` holds the number of games, the references, the
   combinations and the skipped ones; `eta_s` is the estimated time in seconds.
2. State `asking`: the player has not answered yet (refused after the player's time to answer, 120 s by default).
   Follow with `job_wait`.
3. `job_wait` (`job_id`, `cursor`, `timeout_s` up to 50) returns the events after the cursor, the next cursor and the
   state. Call it again with the new cursor until the state is `done`, `interrupted`, `failed` or `refused`. When the
   client gives a `progressToken`, the server sends `notifications/progress` for each game or progress event, and the
   tool that starts a job sends one while the player is asked and one when the job starts.
4. `job_status` gives the state and the last five events at any time.
5. `job_stop` stops this session's job under way.
6. One engine on the card at a time. A second client that starts a job while one runs gets code 4 (`engine_running` or
   `window_busy`).

If the launcher refuses at the start, the error result carries `job_id`, `code`, `reason_id` and `message`.

## Images

`get_shot` returns one capture as a JPEG. Width: 1280 px by default, 1568 at most, from the 1920 px original. `crop` is
`[x, y, w, h]` in the original's pixels.

`compare_shots` pairs two runs' captures by zone, hour and point and returns two pairs a call, so 4 images at most.
`pair` is the index of the first pair to show (default 0); call again with a higher index for the next ones. Each
image is labelled with its run, name, zone, hour and point.

Both tools work only when the player turned on **See the screenshots**. Otherwise the result is code 7,
`consent_refused`. The same applies to the capture resource.

## Resources and prompts

Resources:

| URI | Content |
| --- | --- |
| `coroq://reference/settings.md` | Every setting, its values, when it applies, its constraints. |
| `coroq://reference/variables.md` | The engine's variables an agent may set: none in this version. |
| `coroq://reference/schema.json` | Every JSON line's keys, exit and error codes, reasons, constraints. |
| `coroq://config` | This PC. |
| `coroq://runs` | The results. |
| `coroq://runs/latest` | The newest run's results. |
| `coroq://games` | The library. |
| `coroq://live` | The live figures of the game under way (`get_live_stats`). |
| `coroq://doctor` | This PC's checks and their fixes (`get_pc_checks`). |
| `coroq://crashes` | The crash reports (`list_crashes`). |
| `coroq://logs/launcher` | The last 200 lines of `launcher.log`, masked. |
| `coroq://logs/engine` | The last 200 lines of `engine.log`, masked. |
| `coroq://version` | The version, channel and engine build. |

Resource templates:

| URI template | Content |
| --- | --- |
| `coroq://games/{n}/capabilities` | What the engine saw of a game. |
| `coroq://games/{n}/settings` | A game's settings. |
| `coroq://games/{n}/recommendations` | The settings advised for this PC, with their reasons. |
| `coroq://games/{n}/vram` | The video memory the game's settings ask for. |
| `coroq://games/{n}/saves` | The game's snapshots of the saves. |
| `coroq://crashes/{id}` | One crash report. |
| `coroq://runs/{id}/results` | A run's results. |
| `coroq://runs/{id}/frames.csv?offset={offset}&limit={limit}` | A run's frames, pages of 5000 lines at most. |
| `coroq://runs/{id}/shots/{name}` | A capture, with the player's permission. |
| `coroq://sweeps/{id}` | A sweep or a matrix. |
| `coroq://jobs/{id}/log` | A job's events (NDJSON). |

Prompts:

| Prompt | Arguments | Goal |
| --- | --- | --- |
| `optimize_for_fps` | `game`, `target_fps` | Find the best-looking settings that hold a frame rate on this PC. |
| `compare_profiles` | `game`, `a`, `b` | Measure two profiles against each other, with the noise measured. |
| `inspect_captures` | `a`, `b` | Compare two runs' captures and say what changed in the picture. |
| `optimize_for_60` | `game` | The settings for 60 fps on this PC: the advice and the video memory first, then measured. |
| `find_stutter` | `game` | What stutters and why: shaders, live figures, the last runs' frames, the PC's checks, the logs. |
| `compare_runs` | `a`, `b` | Two runs compared: figures beyond the noise, frames, captures. |
| `diagnose_crash` | `id` (optional) | A crash's cause and its fix, from the report, the engine's log and the PC's checks. |
| `check_this_pc` | none | What to fix on this PC, the most important first. |
| `install_a_mod` | `path` | Check a mod on this PC, show the plan, then install it if the player agrees. |
| `port_a_mod` | `path` (optional) | Turn a mod written for another loader into a script hook, from its source. |

Rules every prompt repeats:

1. Read `get_status` first: the game must be prepared (`prep_incomplete` false) and past its welcome screens.
2. Plan with `bench_plan` before `bench_start`, within the bounds (24 games and 90 minutes by default, 0 in the player's settings meaning this default, or the player's lower ones).
3. The first game of a job is a throwaway, never measured. Keep it.
4. A difference counts only beyond the noise the references measured. `unknown` with reason `drift` means the PC
   changed during the job: do not conclude.
5. Never call a setting without effect before comparing its captures with `compare_shots`.
6. The player is asked before every job and every change: wait with `job_wait`, never retry a refusal (code 7), and
   stop when a family is turned off (code 6, `permission_off`).

## Mods with an AI

Download the mod yourself from its author's page and extract it into a folder of its own. Close the game and Indica's
window: while one of them is open, Indica installs nothing. Then type, with the path of that folder:

> Check the mod in `C:\Mods\MyMod` with Indica, tell me what is missing, then install it if I agree.

The AI reads the files without running them, says which loader or library is missing, and shows where each file would go.
Indica then opens a window of its own to ask you: nothing is copied before you choose **Allow**. After your next session,
ask:

> Did my mods load in Indica? If not, why?

`install_mod` refuses:

- an archive: extract it first;
- a file from a game's folder, and a file that carries the name of one of Indica's own libraries;
- a network drive, a link, and a path that goes back up with `..`;
- a file that is not a 64-bit library, and a mod whose loader is not in Indica yet;
- a different file of the same name, unless `replace` is true. The old one then goes to the removed mods.

It never changes a file of the game: it writes only in Indica's mods folder and settings. What the mod itself does once
the game starts is up to its author: install only what you trust. For the kinds of mods, see [Mods](mods.md).

We have not tried this in the game yet, with ViceHook, ScriptHook or any mod.

### The skill

Indica comes with a skill, `coroq-mods`: the method an AI follows to check a mod, install it, and turn a mod written for
another loader into a script hook, with an example in C and in Rust. A skill is a folder that holds a `SKILL.md`.
Copy the folder `docs\skills\coroq-mods`, which is beside `coroq-cli.exe`, into the skills folder of your client, then
start it again: the client's documentation names that folder. A client that reads no skills can be given the file
itself. The examples have been built and called outside the game, never in it.

## Errors

A failed tool returns `isError: true` and a result `{code, reason_id, error_code, message}`. The code is the launcher's
exit code; `error_code` is the error's text code, `family.motif`, such as `busy.engine-running`. An agent reads
`reason_id` or `error_code`, not the message. The server's own checks return code 2, `usage.bad-argument`, with no
`reason_id`. `coroq-cli explain <code>` says what a code means and how to repair it.

| Code | Family | Meaning |
| --- | --- | --- |
| 0 | | done |
| 1 | `failed` | failed; the error code names what failed |
| 2 | `usage` | wrong arguments, or an unknown profile |
| 3 | `missing` | game, run, capture or profile not found |
| 4 | `busy` | busy: an engine runs, the window is busy, the player is in full screen, or the PC is busy elsewhere |
| 5 | `stopped` | interrupted: stopped, a start from Steam, the job's bounds |
| 6 | `refused` | refused: cannot run here, agents off, not comparable |
| 7 | `consent` | consent missing or refused: the player's dialog, or captures not allowed |
| 8 | `quota` | quota reached |

The list of `reason_id` values is in [cli.md](cli.md), section "Errors and reasons". Protocol errors use JSON-RPC
codes: -32700 (parse error), -32600 (invalid request, batches), -32601 (unknown method), -32602 (unknown tool or bad
parameters), -32603 (the launcher could not be run), -32002 (resource not found), -32003 (capture refused).

## Example session

1. `get_status` with `game: 1`: check that the shaders are `ready`, `prep_incomplete` is false and the welcome screens
   are passed. If not, `prep_start`, then `job_wait`.
2. `bench_plan` with `game: 1`, `factors: {"upscaler_mode": ["quality", "performance"]}`, `set: {"upscaler": "dlss"}`.
   Read the games, the skipped combinations and the minutes.
3. `bench_start` with the same arguments. It returns `{job_id, state: "asking", plan, eta_s}`. The player answers in
   Indica.
4. `job_wait` with the `job_id` and `cursor: 0`. Repeat with the returned `cursor` until `state` is `done`.
5. `list_results`, then `get_result` for the matrix's id, and `compare_results` for two comparable runs. Trust a
   difference only beyond the noise.
6. `list_shots`, then `compare_shots` with the two run ids. If the player did not allow the captures, code 7 comes
   back: say so and stop.
