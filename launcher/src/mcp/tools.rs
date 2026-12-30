// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::sandbox;
use serde_json::{Map, Value, json};

#[derive(Clone, Copy)]
pub enum Kind {
    Game,
    RunId,
    ShotName,
    JobId,
    SessionId,
    ProfileName,
    CrashId,
    SaveId,
    ModName,
    LocalPath,
    Version,
    Int(i64, i64),
    Bool,
    Enum(&'static [&'static str]),
    Settings,
    Pairs,
    Bindings,
    Factors,
    Crop,
    Zones,
}
#[derive(Clone, Copy)]
pub enum Ty {
    N,
    S,
    B,
    O,
    A,
    X,
}
use Ty::{A, B, N, O, S, X};
pub type Output = &'static [(&'static str, Ty)];
pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub about: &'static str,
}
pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    pub params: &'static [Param],
    pub output: Option<Output>,
}
const fn p(name: &'static str, kind: Kind, required: bool, about: &'static str) -> Param {
    Param { name, kind, required, about }
}
const GAME: Param = p("game", Kind::Game, true, "The game's number in list_games.");
const RUN: Param = p("id", Kind::RunId, true, "A run's id from list_results: run:<folder>, sweep:<folder> or sweep:<folder>/step-<n>.");
const JOB: Param = p("job_id", Kind::JobId, true, "The job's id from bench_start, prep_start, launch_game or profile_apply_to_game.");
const MATRIX: &[Param] = &[
    GAME,
    p("factors", Kind::Factors, false, "The settings whose values change, by the catalogue's keys (get_settings_reference): {\"upscaler_mode\": [\"quality\", \"performance\"]}."),
    p("set", Kind::Settings, false, "Settings fixed for every game, the references included: {\"upscaler\": \"dlss\"}."),
    p("strategy", Kind::Enum(&["oat", "grid"]), false, "oat (default): one setting at a time from the base; grid: every combination (bounded)."),
    p("order", Kind::Enum(&["interleaved", "random"]), false, "interleaved (default) or random (with seed); references open, recur every 4 values and close the job either way."),
    p("seed", Kind::Int(0, 2_147_483_647), false, "The seed of a random order."),
    p("repeat", Kind::Int(1, 5), false, "Games per combination (default 1)."),
    p("max_games", Kind::Int(1, 24), false, "A lower bound of games for this job (the player's own bound applies anyway)."),
    p("zones", Kind::Zones, false, "The route's zones each game flies (default [1, 2])."),
    p("profile", Kind::ProfileName, false, "A profile's name (profile_list) as the base instead of the game's own settings."),
    p("shots", Kind::Enum(&["default", "all", "off"]), false, "The captures taken (12 at most)."),
];
const MOD_PATH: Param = p("path", Kind::LocalPath, true, "Where the mod is on this PC, whole: a .dll, a .asi, or the folder its archive was extracted into (C:\\..., or %USERPROFILE%\\... as Indica shows it). An archive is extracted first, by the player.");
const LIST: Output = &[("items", A), ("result", O)];
const STARTED: Output = &[("job_id", S), ("state", S), ("plan", O), ("eta_s", N), ("result", O), ("message", S)];
const CHANGED: Output = &[("command", S), ("mode", S), ("game", X), ("changed", X), ("backup", X)];
const FAILED: Output = &[("code", N), ("reason_id", S), ("error_code", S), ("message", S)];
pub const TOOLS: &[Tool] = &[
    Tool { name: "get_config", title: "This PC", about: "This PC as the engine needs it: cards (VRAM, budget, driver and date, Resizable BAR, DXR, mesh shaders), processor, memory, Windows, displays, hardware scheduling, power plan and mode, battery, and what the engine saw of each game. Nothing that identifies the player or the machine.", read_only: true, destructive: false, idempotent: true, params: &[], output: Some(&[("schema", N), ("command", S), ("detected", X), ("cards", A), ("cpu", O), ("memory", O), ("windows", O), ("displays", A), ("hags", X), ("power_plan", X), ("power", X), ("laptop", X), ("agent", X), ("games", A)]) },
    Tool { name: "list_games", title: "Library", about: "The library's games: number, title, console, shaders' state.", read_only: true, destructive: false, idempotent: true, params: &[], output: Some(LIST) },
    Tool { name: "get_status", title: "Status", about: "What runs now (an engine, the launcher's window and its state, an agent's job) and each game's shaders: ready, partial, building or needed; prep_incomplete; the welcome screens passed. A benchmark needs the game prepared and past its welcome screens.", read_only: true, destructive: false, idempotent: true, params: &[p("game", Kind::Game, false, "One game's number (default: all).")], output: Some(&[("schema", N), ("command", S), ("engine_running", X), ("engines", X), ("window", X), ("window_state", X), ("job", X), ("agent", X), ("games", A)]) },
    Tool { name: "get_settings_reference", title: "Settings reference", about: "The settings' catalogue: each key, its values, default, when it applies, the variable that overrides it, and its constraints (requires). The keys a matrix takes.", read_only: true, destructive: false, idempotent: true, params: &[p("scope", Kind::Enum(&["graphics", "title", "all"]), false, "graphics.json's own fields, the title's, or all (default).")], output: Some(LIST) },
    Tool { name: "get_game_settings", title: "A game's settings", about: "A game's settings in effect, the values its file holds that the engine refuses, and the settings an environment variable imposes.", read_only: true, destructive: false, idempotent: true, params: &[GAME], output: Some(&[("schema", N), ("command", S), ("game", X), ("file", S), ("settings", O), ("refused", X), ("imposed", X), ("exists", B)]) },
    Tool { name: "validate_settings", title: "Validate settings", about: "Checks settings key by key (the catalogue's keys and values) and their constraints, without writing anything.", read_only: true, destructive: false, idempotent: true, params: &[p("settings", Kind::Settings, true, "{\"upscaler\": \"dlss\", \"upscaler_mode\": \"performance\"}")], output: Some(&[("schema", N), ("command", S), ("kind", S), ("valid", B), ("keys", A), ("constraints", X)]) },
    Tool { name: "profile_save", title: "Save a profile", about: "Saves the agent's own profile of settings (agent\\profiles, apart from the player's presets): only the fields these settings write. The player is asked first in Indica, and told when it replaces one.", read_only: false, destructive: true, idempotent: false, params: &[p("name", Kind::ProfileName, true, "The profile's name."), p("settings", Kind::Settings, true, "The settings, by the catalogue's keys.")], output: Some(&[("schema", N), ("command", S), ("name", S), ("settings", O), ("saved_at", S), ("origin", S), ("changes", X), ("status", S)]) },
    Tool { name: "profile_list", title: "Profiles", about: "The agent's profiles.", read_only: true, destructive: false, idempotent: true, params: &[], output: Some(LIST) },
    Tool { name: "profile_delete", title: "Delete a profile", about: "Deletes one of the agent's profiles (never a preset of the player's). The player is asked first in Indica.", read_only: false, destructive: true, idempotent: true, params: &[p("name", Kind::ProfileName, true, "The profile's name.")], output: Some(&[("schema", N), ("command", S), ("name", S), ("status", S)]) },
    Tool { name: "profile_apply_to_game", title: "Apply a profile to a game", about: "Writes a profile into the game's own settings after a backup (profile_restore_game puts it back). The player is asked first in Indica; no answer in time is a refusal.", read_only: false, destructive: true, idempotent: true, params: &[GAME, p("profile", Kind::ProfileName, true, "The profile's name.")], output: Some(STARTED) },
    Tool { name: "profile_restore_game", title: "Restore a game's settings", about: "Puts back the game's settings as they were before a profile or a change was applied (the latest backup). The player is asked first.", read_only: false, destructive: true, idempotent: true, params: &[GAME], output: Some(STARTED) },
    Tool { name: "prep_start", title: "Prepare a game", about: "Starts preparing a game's shaders (a job: follow it with job_wait). The player is asked first in Indica.", read_only: false, destructive: false, idempotent: false, params: &[GAME, p("level", Kind::Enum(&["essential", "complete"]), false, "essential (default) or complete.")], output: Some(STARTED) },
    Tool { name: "bench_plan", title: "Plan a benchmark", about: "The plan of a benchmark job without playing it: its games (a throwaway first, references interleaved, the combinations), what each changes, the combinations skipped and why (a value the base holds is said to be the base's), the minutes. Bounds: 24 games and 90 minutes by default (0 in the player's settings means this default), or the player's lower ones.", read_only: true, destructive: false, idempotent: true, params: MATRIX, output: Some(&[("schema", N), ("command", S), ("mode", S), ("game", X), ("console", X), ("profile", X), ("origin", X), ("strategy", X), ("order", X), ("seed", X), ("repeat", X), ("throwaway", X), ("base", X), ("games", A), ("references", X), ("combinations", X), ("skipped", A), ("estimated_s", N), ("bounds", X), ("dry_run", X)]) },
    Tool { name: "bench_start", title: "Start a benchmark", about: "Starts a benchmark job (bench_plan's plan): the player is asked first in Indica, the game takes the screen and the launcher steps aside. Returns the job's id at once; follow it with job_wait. The noise and the drift are measured by the references; a verdict comes only beyond them.", read_only: false, destructive: false, idempotent: false, params: MATRIX, output: Some(STARTED) },
    Tool { name: "job_status", title: "A job's state", about: "A job's state (asking, running, done, interrupted, failed, refused), its step, its code and reason.", read_only: true, destructive: false, idempotent: true, params: &[JOB], output: Some(&[("job_id", S), ("state", S), ("code", N), ("reason", X), ("events", X), ("cursor", N), ("last", A)]) },
    Tool { name: "job_wait", title: "Wait for a job", about: "Waits up to timeout_s (50 at most) for a job's next events after cursor; returns them, the next cursor and the state. Call again until the state is done, interrupted, failed or refused.", read_only: true, destructive: false, idempotent: true, params: &[JOB, p("cursor", Kind::Int(0, 1_000_000), false, "The events already read (0: from the start)."), p("timeout_s", Kind::Int(1, 50), false, "Seconds to wait (default 45).")], output: Some(&[("job_id", S), ("state", S), ("code", N), ("reason", X), ("events", A), ("cursor", N)]) },
    Tool { name: "job_stop", title: "Stop a job", about: "Stops this session's own job under way: its game ends as Esc ends it; the job ends interrupted.", read_only: false, destructive: true, idempotent: true, params: &[JOB], output: Some(&[("schema", N), ("command", S), ("status", S), ("job_id", S)]) },
    Tool { name: "list_results", title: "Results", about: "The benchmarks' results, newest first: id, status, figures, marks (origin, automated, sweep and step, throwaway, first_after_prep, driver_busy...).", read_only: true, destructive: false, idempotent: true, params: &[p("limit", Kind::Int(1, 500), false, "At most this many (default 50).")], output: Some(LIST) },
    Tool { name: "get_result", title: "A result", about: "A run's results (summary, or full), the settings applied, its marks, its pipelines counted, its captures counted.", read_only: true, destructive: false, idempotent: true, params: &[RUN, p("detail", Kind::Enum(&["summary", "full"]), false, "summary (default) or full.")], output: Some(&[("schema", N), ("command", S), ("id", S), ("kind", S), ("parent", X), ("sweep", X), ("results", X), ("settings_applied", X), ("marks", X), ("pipelines", X), ("shots", X), ("files", A)]) },
    Tool { name: "compare_results", title: "Compare two results", about: "Two runs compared: refused when they are not comparable (route, save, version, driver, console, output); a difference only beyond the known noise.", read_only: true, destructive: false, idempotent: true, params: &[p("a", Kind::RunId, true, "The first run's id."), p("b", Kind::RunId, true, "The second run's id.")], output: Some(&[("schema", N), ("command", S), ("a", X), ("b", X), ("comparable", B), ("differences", X), ("noise_pct", X), ("fps_pct", X), ("low1_pct", X), ("over100_delta", X), ("verdict", X), ("reason", X)]) },
    Tool { name: "get_frames", title: "Frame times", about: "A run's frame times by slices (least, mean, most), a histogram, every stutter over 50 and 100 ms with its zone and phase, the card's clocks and the driver's load on the same clock; frames paged with offset and limit. Each list holds 500 items at most by default (most): slices merged into wider ones, the stutters, clocks and probe cut, the items left out counted in truncated; narrow with zone or widen step_ms.", read_only: true, destructive: false, idempotent: true, params: &[RUN, p("zone", Kind::Int(1, 16), false, "One zone only."), p("step_ms", Kind::Int(10, 10_000), false, "The slices' width (default 100)."), p("offset", Kind::Int(0, 100_000_000), false, "The first frame of the page."), p("limit", Kind::Int(1, 5000), false, "Frames in the page (none without it)."), p("most", Kind::Int(10, 3000), false, "Items at most in each of slices, stutters, clocks and probe (default 500).")], output: Some(&[("schema", N), ("command", S), ("id", S), ("zone", X), ("step_ms", N), ("slices", A), ("histogram", X), ("stutters", A), ("clocks", A), ("probe", A), ("frames", X), ("offset", X), ("next_offset", X), ("truncated", O)]) },
    Tool { name: "list_shots", title: "A run's captures", about: "The captures a run took: name, zone, hour, point.", read_only: true, destructive: false, idempotent: true, params: &[RUN], output: Some(LIST) },
    Tool { name: "get_shot", title: "A capture", about: "A capture as an image (1280 pixels wide by default, 1568 at most), cropped from the 1920-pixel original if asked. Only when the player allowed agents to see the captures; the image then goes to the AI's provider.", read_only: true, destructive: false, idempotent: true, params: &[RUN, p("name", Kind::ShotName, true, "The capture's name (list_shots)."), p("max_width", Kind::Int(160, 1568), false, "Width at most (default 1280)."), p("crop", Kind::Crop, false, "[x, y, w, h] in the original's pixels.")], output: None },
    Tool { name: "compare_shots", title: "Compare captures", about: "Two runs' captures paired by zone, hour and point, as images side by side (4 images at most a call). Only when the player allowed agents to see the captures. Look at them before calling a setting without effect.", read_only: true, destructive: false, idempotent: true, params: &[p("a", Kind::RunId, true, "The first run's id."), p("b", Kind::RunId, true, "The second run's id."), p("pair", Kind::Int(0, 100), false, "Which pair first (default 0)."), p("max_width", Kind::Int(160, 1568), false, "Width at most (default 1280).")], output: None },
    Tool { name: "list_sessions", title: "Measured sessions", about: "The measured sessions (a game played with \"Measure this session\").", read_only: true, destructive: false, idempotent: true, params: &[], output: Some(LIST) },
    Tool { name: "get_session", title: "A measured session", about: "A measured session's figures by minute.", read_only: true, destructive: false, idempotent: true, params: &[p("id", Kind::SessionId, true, "session:<name> from list_sessions.")], output: Some(&[("schema", N), ("command", S), ("id", S), ("results", X), ("files", A)]) },
    Tool { name: "send_preview", title: "No longer available", about: "No longer available: results stay on this PC.", read_only: true, destructive: false, idempotent: true, params: &[RUN], output: Some(FAILED) },
    Tool { name: "send_results", title: "No longer available", about: "No longer available: results stay on this PC.", read_only: false, destructive: false, idempotent: false, params: &[RUN], output: Some(FAILED) },
    Tool { name: "get_live_stats", title: "Live figures", about: "The game that runs now, read live: frame rate (displayed and rendered), frame time and its 1% low, the processor's and the card's time a frame, what limits it, graphics and system memory, shaders compiling, the upscaler, the console. Refused with code 3 (game_not_running) when no game runs.", read_only: true, destructive: false, idempotent: true, params: &[], output: Some(&[("running", B), ("game", X), ("fps", N), ("displayed_fps", N), ("rendered_fps", N), ("frame_ms", N), ("low1_fps", N), ("cpu_ms", N), ("gpu_ms", N), ("gpu_busy_percent", N), ("limited_by", S), ("vram_used_mb", N), ("vram_budget_mb", N), ("ram_private_mb", N), ("shaders", X), ("upscaler", X), ("console", S), ("age_ms", N)]) },
    Tool { name: "launch_game", title: "Start a game", about: "Starts a game from the library for the player (a job: follow it with job_wait). The player is asked first in Indica; the game takes the screen. profile applies to this start only.", read_only: false, destructive: false, idempotent: false, params: &[GAME, p("profile", Kind::ProfileName, false, "A preset's or an agent profile's name (profile_list), for this start only.")], output: Some(STARTED) },
    Tool { name: "stop_game", title: "Stop the game", about: "Ends the game that runs now, as quitting it does: what was not saved in the game is lost. The player is asked first in Indica.", read_only: false, destructive: true, idempotent: true, params: &[], output: Some(&[("command", S), ("game", X), ("status", S)]) },
    Tool { name: "set_game_settings", title: "Change a game's settings", about: "Changes some of a game's own settings, by the catalogue's keys and values (get_settings_reference), after a backup (profile_restore_game puts it back). The player is asked first in Indica.", read_only: false, destructive: true, idempotent: true, params: &[GAME, p("settings", Kind::Pairs, true, "The settings to change: {\"upscaler\": \"dlss\", \"upscaler_mode\": \"performance\"}.")], output: Some(CHANGED) },
    Tool { name: "reset_game_settings", title: "Reset a game's settings", about: "Puts a game's settings back to Indica's recommendation for this PC, after a backup. The player is asked first in Indica.", read_only: false, destructive: true, idempotent: true, params: &[GAME], output: Some(CHANGED) },
    Tool { name: "get_recommendations", title: "Recommended settings", about: "The settings Indica recommends for a game on this PC, as changes from the game's own: key, from, to, reason. Changes nothing.", read_only: true, destructive: false, idempotent: true, params: &[GAME], output: Some(LIST) },
    Tool { name: "apply_recommendations", title: "Apply the recommendations", about: "Writes the recommended settings (get_recommendations) into the game's own, after a backup. The player is asked first in Indica.", read_only: false, destructive: true, idempotent: true, params: &[GAME], output: Some(CHANGED) },
    Tool { name: "estimate_vram", title: "Graphics memory estimate", about: "The graphics memory a game takes with its settings, or with the settings given changed: the estimate, the card's budget, whether it fits, the headroom and the parts. Changes nothing.", read_only: true, destructive: false, idempotent: true, params: &[GAME, p("settings", Kind::Settings, false, "Settings to try instead of the game's: {\"texture_quality\": \"high\"}.")], output: Some(&[("command", S), ("game", X), ("estimate_mb", N), ("budget_mb", N), ("card_mb", N), ("fits", B), ("headroom_mb", N), ("parts", X), ("settings", X)]) },
    Tool { name: "get_pc_checks", title: "PC checks", about: "This PC checked as the engine needs it: each check's id, label, status (ok, warn, fail, unknown), value and fix, most important first, and the counts.", read_only: true, destructive: false, idempotent: true, params: &[], output: Some(LIST) },
    Tool { name: "list_crashes", title: "Crash reports", about: "The crash reports, newest first: id, time, game, cause, module, summary.", read_only: true, destructive: false, idempotent: true, params: &[p("limit", Kind::Int(1, 200), false, "At most this many (default: the launcher's).")], output: Some(LIST) },
    Tool { name: "get_crash", title: "A crash report", about: "One crash report: time, game, cause, module, summary, the exit code, whether the game froze, and the report itself, paths masked.", read_only: true, destructive: false, idempotent: true, params: &[p("id", Kind::CrashId, true, "crash:<name> from list_crashes.")], output: Some(&[("id", S), ("at", S), ("game", X), ("cause", X), ("module", X), ("summary", X), ("exit", X), ("frozen", B), ("report", X)]) },
    Tool { name: "get_logs", title: "Logs", about: "The last lines of the launcher's log or the engine's, paths masked.", read_only: true, destructive: false, idempotent: true, params: &[p("source", Kind::Enum(&["launcher", "engine"]), false, "launcher (default) or engine."), p("tail", Kind::Int(1, 2000), false, "Lines from the end (default 200).")], output: Some(&[("source", S), ("file", S), ("lines", A), ("truncated", B)]) },
    Tool { name: "list_saves", title: "Save snapshots", about: "A game's save snapshots, newest first: id, time, reason, size.", read_only: true, destructive: false, idempotent: true, params: &[GAME], output: Some(LIST) },
    Tool { name: "snapshot_save", title: "Snapshot the saves", about: "Copies a game's saves into a new snapshot (list_saves lists them). The player is asked first in Indica.", read_only: false, destructive: false, idempotent: false, params: &[GAME], output: Some(&[("game", X), ("id", S)]) },
    Tool { name: "restore_save", title: "Restore a save snapshot", about: "Puts a snapshot of a game's saves back, after a backup of the saves it replaces. The player is asked first in Indica.", read_only: false, destructive: true, idempotent: true, params: &[GAME, p("id", Kind::SaveId, true, "save:<name> from list_saves.")], output: Some(&[("game", X), ("restored", X), ("backup", X)]) },
    Tool { name: "check_mod", title: "Check a mod's files", about: "Reads a mod already on this PC, a file or a folder, without ever running it: for each .dll and .asi, its kind (mod, script, hook, plugin, not_64_bit, not_a_library), the loader it needs and whether Indica has it, the libraries missing here, where it goes, and signs that it draws over the game. The programs found beside it are named: never run them.", read_only: true, destructive: false, idempotent: true, params: &[MOD_PATH], output: Some(LIST) },
    Tool { name: "install_mod", title: "Install a mod", about: "Puts a mod already on this PC in its place: copied into Indica's mods folder and turned on, or used where it is when it is a script hook. By default it only shows the plan (dry_run): tell the player what it says, then call again with dry_run false once they agree. Indica then asks the player in its own window. Downloads nothing, opens no archive, writes only in Indica's mods folder and settings. Takes nothing from a game's folder, nothing named like one of Indica's own libraries, and replaces a different file only with replace, keeping the old one.", read_only: false, destructive: true, idempotent: true, params: &[MOD_PATH, p("dry_run", Kind::Bool, false, "true (default): the plan only, nothing written; false: install."), p("replace", Kind::Bool, false, "true: put this file in place of a different one of the same name, kept with the removed mods (default false).")], output: Some(&[("command", S), ("mode", S), ("dry_run", B), ("applied", B), ("action", S), ("name", S), ("kind", S), ("from", S), ("to", S), ("files", N), ("replaces", B), ("loader", S), ("needs", A), ("draws", B), ("programs", A), ("own_lists", A), ("blocked", S)]) },
    Tool { name: "get_mods_status", title: "What the mods did", about: "What the last session did with each mod, from its log: loaded, left_to_loader, failed (with why, and the libraries it needs), conflict, not_in_last_start, off, or unknown when the log of a long game no longer holds its start; when that game started, and whether one runs now.", read_only: true, destructive: false, idempotent: true, params: &[], output: Some(LIST) },
    Tool { name: "list_mods", title: "Mods", about: "The library's mods and script hooks: name, on or off, load order, kind, folder.", read_only: true, destructive: false, idempotent: true, params: &[], output: Some(LIST) },
    Tool { name: "set_mod_enabled", title: "Turn a mod on or off", about: "Turns a mod on or off; it applies at the game's next start. The player is asked first in Indica.", read_only: false, destructive: true, idempotent: true, params: &[p("name", Kind::ModName, true, "The mod's name (list_mods)."), p("enabled", Kind::Bool, true, "true: on; false: off.")], output: Some(&[("name", S), ("enabled", B)]) },
    Tool { name: "shader_cache_status", title: "Shader caches", about: "Each game's shader cache, or one game's: shaders' state, prepared, pipelines, what is left for complete, its size.", read_only: true, destructive: false, idempotent: true, params: &[p("game", Kind::Game, false, "One game's number (default: all).")], output: Some(LIST) },
    Tool { name: "clear_shader_cache", title: "Clear a shader cache", about: "Deletes a game's shader cache: the game compiles its shaders again until prep_start prepares them. The player is asked first in Indica.", read_only: false, destructive: true, idempotent: true, params: &[GAME], output: Some(&[("game", X), ("cleared_mb", N)]) },
    Tool { name: "get_bindings", title: "Controls", about: "The controls' bindings (keyboard, mouse, controller), as the launcher exports them.", read_only: true, destructive: false, idempotent: true, params: &[], output: Some(&[("bindings", O), ("file", S)]) },
    Tool { name: "set_bindings", title: "Change the controls", about: "Replaces the controls' bindings with those given, in get_bindings's form (64 KB at most), after a backup. The player is asked first in Indica.", read_only: false, destructive: true, idempotent: true, params: &[p("bindings", Kind::Bindings, true, "The bindings, as get_bindings gives them.")], output: Some(&[("status", S), ("backup", X)]) },
    Tool { name: "get_version", title: "Version", about: "Indica's version and channel, the engine's version and the command line's schema.", read_only: true, destructive: false, idempotent: true, params: &[], output: Some(&[("version", S), ("channel", S), ("engine_version", X), ("schema", N), ("protocol_versions", X)]) },
    Tool { name: "get_changelog", title: "Release notes", about: "A release's notes from the local cache, verified: the installed version's, or the one given. Never downloads.", read_only: true, destructive: false, idempotent: true, params: &[p("version", Kind::Version, false, "X.Y.Z or X.Y.Z-test.N (default: the installed version).")], output: Some(&[("schema", N), ("command", S), ("version", S), ("date", X), ("language", S), ("groups", O)]) },
];
pub const FRAMES_MOST: usize = 500;
pub fn fit_frames(v: &mut Value, most: usize) {
    let most = most.max(1);
    let mut cut = Map::new();
    if let Some(slices) = v["slices"].as_array().filter(|a| a.len() > most).cloned() {
        let k = slices.len().div_ceil(most);
        let f = |s: &Value, key: &str| s[key].as_f64().unwrap_or(0.0);
        let merged: Vec<Value> = slices
            .chunks(k)
            .map(|c| {
                let frames: f64 = c.iter().map(|s| f(s, "frames")).sum();
                let mean = if frames > 0.0 { c.iter().map(|s| f(s, "mean") * f(s, "frames")).sum::<f64>() / frames } else { 0.0 };
                let least = c.iter().map(|s| f(s, "min")).fold(f64::INFINITY, f64::min);
                let peak = c.iter().map(|s| f(s, "max")).fold(0.0, f64::max);
                json!({"t": c[0]["t"], "min": least, "mean": (mean * 100.0).round() / 100.0, "max": peak, "frames": frames as u64})
            })
            .collect();
        cut.insert("slices".into(), json!(slices.len() - merged.len()));
        if let Some(step) = v["step_ms"].as_u64() {
            v["step_ms"] = json!(step * k as u64);
        }
        v["slices"] = Value::Array(merged);
    }
    for key in ["stutters", "clocks", "probe"] {
        if let Some(a) = v[key].as_array_mut().filter(|a| a.len() > most) {
            cut.insert(key.into(), json!(a.len() - most));
            a.truncate(most);
        }
    }
    if !cut.is_empty() {
        v["truncated"] = Value::Object(cut);
    }
}
pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

fn schema_of(kind: Kind, about: &str) -> Value {
    let mut v = match kind {
        Kind::Game => json!({"type": "integer", "minimum": 1, "maximum": 500}),
        Kind::RunId => json!({"type": "string", "pattern": "^(run|sweep):[0-9]{8}-[0-9]{6}(-[a-z0-9]{1,32})?(/(step|run|config)-[0-9]{1,3})?$"}),
        Kind::ShotName => json!({"type": "string", "pattern": "^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$"}),
        Kind::JobId => json!({"type": "string", "pattern": "^job:[0-9]{8}-[0-9]{6}-[0-9a-f]{4}$"}),
        Kind::SessionId => json!({"type": "string", "pattern": "^session:[A-Za-z0-9_.-]{1,80}$"}),
        Kind::ProfileName => json!({"type": "string", "minLength": 1, "maxLength": 40, "pattern": "^[\\p{L}\\p{N} _-]+$"}),
        Kind::CrashId => json!({"type": "string", "pattern": "^crash:[A-Za-z0-9][A-Za-z0-9_.-]{0,79}$"}),
        Kind::SaveId => json!({"type": "string", "pattern": "^save:[A-Za-z0-9][A-Za-z0-9_.-]{0,79}$"}),
        Kind::ModName => json!({"type": "string", "pattern": "^[^\\u0000-\\u001f\\\\/:*?\"<>|; .-][^\\u0000-\\u001f\\\\/:*?\"<>|;]{0,127}$"}),
        Kind::LocalPath => json!({"type": "string", "maxLength": sandbox::MOST_PATH, "pattern": "^([A-Za-z]:|%(LOCALAPPDATA|APPDATA|USERPROFILE)%)[\\\\/][^*?\"<>|:]+$"}),
        Kind::Version => json!({"type": "string", "maxLength": 40, "pattern": "^[0-9]+\\.[0-9]+\\.[0-9]+(-[a-z]+\\.[0-9]+)?$"}),
        Kind::Int(a, b) => json!({"type": "integer", "minimum": a, "maximum": b}),
        Kind::Bool => json!({"type": "boolean"}),
        Kind::Enum(values) => json!({"type": "string", "enum": values}),
        Kind::Settings => json!({"type": "object", "maxProperties": 32, "additionalProperties": {"type": "string", "maxLength": 64}, "propertyNames": {"pattern": "^[a-z][a-z0-9_.]{0,63}$"}}),
        Kind::Pairs => json!({"type": "object", "minProperties": 1, "maxProperties": 32, "additionalProperties": {"type": "string", "maxLength": 64}, "propertyNames": {"pattern": "^[a-z][a-z0-9_.]{0,63}$"}}),
        Kind::Bindings => json!({"type": "object"}),
        Kind::Factors => json!({"type": "object", "maxProperties": 8, "propertyNames": {"pattern": "^[a-z][a-z0-9_]{0,63}$"},
            "additionalProperties": {"type": "array", "minItems": 1, "maxItems": 16, "items": {"type": "string", "maxLength": 64}}}),
        Kind::Crop => json!({"type": "array", "minItems": 4, "maxItems": 4, "items": {"type": "integer", "minimum": 0, "maximum": 16384}}),
        Kind::Zones => json!({"type": "array", "minItems": 1, "maxItems": 16, "items": {"type": "integer", "minimum": 1, "maximum": 16}}),
    };
    v["description"] = Value::String(about.to_string());
    v
}
fn output_of(out: Output) -> Value {
    let props: Map<String, Value> = out
        .iter()
        .map(|(k, ty)| {
            let v = match ty {
                N => json!({"type": ["number", "null"]}),
                S => json!({"type": ["string", "null"]}),
                B => json!({"type": ["boolean", "null"]}),
                O => json!({"type": ["object", "null"]}),
                A => json!({"type": ["array", "null"]}),
                X => json!({}),
            };
            (k.to_string(), v)
        })
        .collect();
    json!({"type": "object", "properties": props, "additionalProperties": true})
}
pub fn describe(t: &Tool, version: &str) -> Value {
    let mut props = Map::new();
    for p in t.params {
        props.insert(p.name.to_string(), schema_of(p.kind, p.about));
    }
    let required: Vec<&str> = t.params.iter().filter(|p| p.required).map(|p| p.name).collect();
    let mut v = json!({
        "name": t.name,
        "title": t.title,
        "description": t.about,
        "inputSchema": {"type": "object", "properties": props, "required": required, "additionalProperties": false},
        "annotations": {"title": t.title, "readOnlyHint": t.read_only, "destructiveHint": t.destructive, "idempotentHint": t.idempotent, "openWorldHint": false}
    });
    if let Some(out) = t.output.filter(|_| version >= "2025-06-18") {
        v["outputSchema"] = output_of(out);
    }
    v
}

fn key_ok(k: &str) -> bool {
    !k.is_empty() && k.len() <= 64 && k.as_bytes()[0].is_ascii_lowercase() && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}
fn word_ok(v: &str) -> bool {
    !v.is_empty() && v.len() <= 64 && !v.chars().any(|c| c.is_control() || c == ';' || c == '=' || c == ',')
}
fn settings_ok(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.len() <= 32 && o.iter().all(|(k, x)| key_ok(k) && x.as_str().is_some_and(word_ok)))
}
pub fn check(t: &Tool, args: &Value) -> Result<(), String> {
    let empty = Map::new();
    let obj = match args {
        Value::Object(o) => o,
        Value::Null => &empty,
        _ => return Err("arguments: an object".into()),
    };
    for k in obj.keys() {
        if !t.params.iter().any(|p| p.name == k) {
            return Err(format!("{k}: not an input of {}", t.name));
        }
    }
    for p in t.params {
        let Some(v) = obj.get(p.name) else {
            if p.required {
                return Err(format!("{}: required", p.name));
            }
            continue;
        };
        let ok = match p.kind {
            Kind::Game => v.as_u64().is_some_and(|n| (1..=500).contains(&n)) || v.as_str().is_some_and(sandbox::game),
            Kind::RunId => v.as_str().is_some_and(sandbox::run_id),
            Kind::ShotName => v.as_str().is_some_and(sandbox::shot_name),
            Kind::JobId => v.as_str().is_some_and(sandbox::job_id),
            Kind::SessionId => v.as_str().is_some_and(sandbox::session_id),
            Kind::ProfileName => v.as_str().is_some_and(sandbox::profile_name),
            Kind::CrashId => v.as_str().is_some_and(sandbox::crash_id),
            Kind::SaveId => v.as_str().is_some_and(sandbox::save_id),
            Kind::ModName => v.as_str().is_some_and(sandbox::mod_name),
            Kind::LocalPath => v.as_str().is_some_and(sandbox::local_path),
            Kind::Version => v.as_str().is_some_and(sandbox::version),
            Kind::Int(a, b) => v.as_i64().is_some_and(|n| n >= a && n <= b),
            Kind::Bool => v.is_boolean(),
            Kind::Enum(values) => v.as_str().is_some_and(|s| values.contains(&s)),
            Kind::Settings => settings_ok(v),
            Kind::Pairs => settings_ok(v) && v.as_object().is_some_and(|o| !o.is_empty()),
            Kind::Bindings => v.is_object() && json!({"bindings": v}).to_string().len() <= super::MOST_SETTINGS,
            Kind::Factors => v.as_object().is_some_and(|o| {
                !o.is_empty()
                    && o.len() <= 8
                    && o.iter().all(|(k, x)| {
                        key_ok(k) && x.as_array().is_some_and(|a| !a.is_empty() && a.len() <= 16 && a.iter().all(|w| w.as_str().is_some_and(word_ok)))
                    })
            }),
            Kind::Crop => v.as_array().is_some_and(|a| a.len() == 4 && a.iter().all(|n| n.as_u64().is_some_and(|n| n <= 16384))) && v[2].as_u64() >= Some(16) && v[3].as_u64() >= Some(16),
            Kind::Zones => v.as_array().is_some_and(|a| !a.is_empty() && a.len() <= 16 && a.iter().all(|n| n.as_u64().is_some_and(|n| (1..=16).contains(&n)))),
        };
        if !ok {
            return Err(format!("{}: not a valid value (see the tool's input schema)", p.name));
        }
    }
    Ok(())
}

pub fn text(v: &Value, key: &str) -> Option<String> {
    match &v[key] {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
pub fn bench_args(a: &Value) -> Vec<String> {
    let mut args = vec!["bench".to_string(), text(a, "game").unwrap_or_default()];
    if let Some(f) = a["factors"].as_object() {
        args.push("--matrix".into());
        args.push(Value::Object(f.clone()).to_string());
    }
    if let Some(s) = a["set"].as_object() {
        for (k, v) in s {
            args.push("--set".into());
            args.push(format!("{k}={}", v.as_str().unwrap_or_default()));
        }
    }
    for (name, flag) in [("strategy", "--strategy"), ("order", "--order"), ("seed", "--seed"), ("repeat", "--repeat"), ("max_games", "--max-games"), ("profile", "--profile"), ("shots", "--shots")] {
        if let Some(v) = text(a, name) {
            args.push(flag.into());
            args.push(v);
        }
    }
    if let Some(z) = a["zones"].as_array() {
        args.push("--zones".into());
        args.push(z.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
    }
    args
}
fn pairs(a: &Value, key: &str, flag: Option<&str>) -> Vec<String> {
    let mut out = vec![];
    for (k, v) in a[key].as_object().into_iter().flatten() {
        out.extend(flag.map(String::from));
        out.push(format!("{k}={}", v.as_str().unwrap_or_default()));
    }
    out
}
fn optional(mut args: Vec<String>, a: &Value, key: &str, flag: Option<&str>) -> Vec<String> {
    if let Some(v) = text(a, key) {
        args.extend(flag.map(String::from));
        args.push(v);
    }
    args
}
pub fn read_args(name: &str, a: &Value) -> Option<Vec<String>> {
    let s = |k: &str| text(a, k).unwrap_or_default();
    let w = |words: &[&str]| words.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let args: Vec<String> = match name {
        "get_live_stats" => w(&["live"]),
        "get_recommendations" => vec!["recommend".into(), s("game")],
        "estimate_vram" => [vec!["vram".into(), s("game")], pairs(a, "settings", Some("--set"))].concat(),
        "get_pc_checks" => w(&["doctor"]),
        "list_crashes" => optional(w(&["crash", "list"]), a, "limit", Some("--limit")),
        "get_crash" => vec!["crash".into(), "show".into(), s("id")],
        "get_logs" => vec![
            "logs".into(),
            format!("--{}", text(a, "source").unwrap_or_else(|| "launcher".into())),
            "--tail".into(),
            text(a, "tail").unwrap_or_else(|| "200".into()),
        ],
        "list_saves" => vec!["saves".into(), "list".into(), s("game")],
        "list_mods" => w(&["mods", "list"]),
        "check_mod" => vec!["mods".into(), "check".into(), s("path")],
        "get_mods_status" => w(&["mods", "status"]),
        "shader_cache_status" => optional(w(&["shaders", "status"]), a, "game", None),
        "get_bindings" => w(&["controls", "export"]),
        "get_version" => w(&["version"]),
        "get_changelog" => optional(w(&["changelog"]), a, "version", None),
        "get_config" => vec!["config".into()],
        "list_games" => vec!["list".into()],
        "get_status" => match text(a, "game") {
            Some(g) => vec!["status".into(), g],
            None => vec!["status".into()],
        },
        "get_settings_reference" => vec!["settings".into(), "--scope".into(), text(a, "scope").unwrap_or_else(|| "all".into())],
        "get_game_settings" => vec!["settings".into(), "get".into(), s("game")],
        "profile_list" => vec!["profile".into(), "list".into()],
        "list_results" => {
            let mut v = vec!["results".into(), "list".into()];
            if let Some(l) = text(a, "limit") {
                v.push("--limit".into());
                v.push(l);
            }
            v
        }
        "get_result" => {
            let mut v = vec!["results".into(), "show".into(), s("id")];
            if let Some(d) = text(a, "detail") {
                v.push("--detail".into());
                v.push(d);
            }
            v
        }
        "compare_results" => vec!["results".into(), "compare".into(), s("a"), s("b")],
        "get_frames" => {
            let mut v = vec!["results".into(), "frames".into(), s("id")];
            for (name, flag) in [("zone", "--zone"), ("step_ms", "--step-ms"), ("offset", "--offset"), ("limit", "--limit")] {
                if let Some(x) = text(a, name) {
                    v.push(flag.into());
                    v.push(x);
                }
            }
            v
        }
        "list_shots" => vec!["shots".into(), "list".into(), s("id")],
        "list_sessions" => vec!["sessions".into(), "list".into()],
        "get_session" => vec!["sessions".into(), "show".into(), s("id")],
        "send_preview" => vec!["send".into(), s("id"), "--preview".into()],
        "bench_plan" => {
            let mut v = bench_args(a);
            v.push("--dry-run".into());
            v
        }
        _ => return None,
    };
    Some(args)
}
pub fn change_args(name: &str, a: &Value) -> Option<Vec<String>> {
    let s = |k: &str| text(a, k).unwrap_or_default();
    let w = |words: &[&str]| words.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    Some(match name {
        "profile_delete" => vec!["profile".into(), "delete".into(), s("name")],
        "send_results" => vec!["send".into(), s("id")],
        "job_stop" => vec!["stop".into(), "--job".into(), s("job_id")],
        "stop_game" => w(&["stop-game"]),
        "set_game_settings" => [vec!["settings".into(), "set".into(), s("game")], pairs(a, "settings", None)].concat(),
        "reset_game_settings" => vec!["settings".into(), "reset".into(), s("game")],
        "apply_recommendations" => vec!["recommend".into(), s("game"), "--apply".into()],
        "snapshot_save" => vec!["saves".into(), "snapshot".into(), s("game")],
        "restore_save" => vec!["saves".into(), "restore".into(), s("game"), s("id")],
        "set_mod_enabled" => vec!["mods".into(), if a["enabled"] == true { "enable" } else { "disable" }.into(), s("name")],
        "install_mod" => {
            let mut v = vec!["mods".into(), "add".into(), s("path")];
            if a["dry_run"] != false {
                v.push("--dry-run".into());
            }
            if a["replace"] == true {
                v.push("--replace".into());
            }
            v
        }
        "clear_shader_cache" => vec!["shaders".into(), "clear".into(), s("game")],
        _ => return None,
    })
}
