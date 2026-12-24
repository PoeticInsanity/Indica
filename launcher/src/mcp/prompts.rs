// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::{Value, json};

const RULES: &str = "Rules: (1) Read get_status first: a benchmark needs the game prepared (prep_incomplete false) and past its \
welcome screens. (2) Plan with bench_plan before bench_start; stay within the bounds (24 games and 90 minutes by default, 0 in the player's settings meaning this default, or the player's lower ones). \
(3) The first game of a job is a throwaway, never measured: keep it. (4) A difference counts only beyond the noise the references \
measured; 'unknown' with reason 'drift' means the PC changed during the job: do not conclude. (5) Never call a setting without effect \
before comparing its captures (compare_shots); performance alone says nothing of the picture. (6) The player is asked in Indica \
before every job: wait with job_wait, never retry a refusal (code 7).";
const CONSENT: &str = "Consent: every change (settings, saves, mods, shaders, controls, a game started or stopped) is asked of the player in \
Indica, after a backup where one applies. Change nothing the player did not ask for. A refusal is final: never retry code 7; code 6 with \
reason permission_off means the player turned that kind of request off: say so and stop.";

pub fn list() -> Vec<Value> {
    vec![
        json!({"name": "optimize_for_fps", "title": "Optimize my settings for a frame rate", "description": "Find the best-looking settings that hold a target frame rate on this PC.",
            "arguments": [{"name": "game", "description": "The game's number in list_games", "required": true}, {"name": "target_fps", "description": "The frame rate to hold, for instance 60", "required": true}]}),
        json!({"name": "compare_profiles", "title": "Compare two profiles", "description": "Measure two profiles of settings against each other, with the noise measured.",
            "arguments": [{"name": "game", "description": "The game's number", "required": true}, {"name": "a", "description": "The first profile's name", "required": true}, {"name": "b", "description": "The second profile's name", "required": true}]}),
        json!({"name": "inspect_captures", "title": "Inspect the captures", "description": "Look at two runs' captures side by side and say what changed in the picture.",
            "arguments": [{"name": "a", "description": "The first run's id", "required": true}, {"name": "b", "description": "The second run's id", "required": true}]}),
        json!({"name": "optimize_for_60", "title": "Optimize a game for 60 fps", "description": "Reach 60 frames a second in a game on this PC with the least loss in the picture, measured.",
            "arguments": [{"name": "game", "description": "The game's number in list_games", "required": true}]}),
        json!({"name": "find_stutter", "title": "Find the stutter", "description": "Say what makes a game stutter on this PC, and why.",
            "arguments": [{"name": "game", "description": "The game's number in list_games", "required": true}]}),
        json!({"name": "compare_runs", "title": "Compare two runs", "description": "Compare two benchmark runs: figures, frame times and captures.",
            "arguments": [{"name": "a", "description": "The first run's id", "required": true}, {"name": "b", "description": "The second run's id", "required": true}]}),
        json!({"name": "diagnose_crash", "title": "Diagnose a crash", "description": "Say why a game crashed and how to repair it.",
            "arguments": [{"name": "id", "description": "The crash report's id (default: the newest)", "required": false}]}),
        json!({"name": "check_this_pc", "title": "Check this PC", "description": "List what to fix on this PC for Indica, most important first.", "arguments": []}),
    ]
}
fn arg(params: &Value, name: &str) -> Result<String, (i64, String)> {
    let v = &params["arguments"][name];
    let s = v.as_str().map(String::from).or_else(|| v.as_u64().map(|n| n.to_string())).ok_or((-32602, format!("{name}: required")))?;
    if s.len() > 80 || s.chars().any(|c| c.is_control()) {
        return Err((-32602, format!("{name}: not a valid value")));
    }
    Ok(s)
}
pub fn get(params: &Value) -> Result<Value, (i64, String)> {
    let name = params["name"].as_str().ok_or((-32602, "name: required".to_string()))?;
    let (description, text) = match name {
        "optimize_for_fps" => {
            let (game, fps) = (arg(params, "game")?, arg(params, "target_fps")?);
            ("Optimize my settings for a frame rate", format!(
                "Find the best-looking settings for game {game} that hold {fps} frames a second on this PC. Read get_config and get_game_settings, \
                 then get_settings_reference for the keys and their constraints. Measure the settings that cost the most first (upscaler and its mode, \
                 ray tracing, frame generation), one at a time (strategy oat), from the game's own settings. Report each setting's measured cost with \
                 its noise, propose a profile (profile_save), and apply it only if I ask (profile_apply_to_game). {RULES}"))
        }
        "compare_profiles" => {
            let (game, a, b) = (arg(params, "game")?, arg(params, "a")?, arg(params, "b")?);
            ("Compare two profiles", format!(
                "Compare the profiles {a} and {b} on game {game}. Use bench_plan with each profile as the base (two jobs, or a matrix whose factors \
                 are the settings they differ by), run them with bench_start, then compare_results on comparable runs only, and compare_shots for \
                 the picture. Say which is faster beyond the noise, and what each costs in the picture. {RULES}"))
        }
        "inspect_captures" => {
            let (a, b) = (arg(params, "a")?, arg(params, "b")?);
            ("Inspect the captures", format!(
                "Compare the captures of runs {a} and {b} (compare_shots; crop with get_shot to look closer). Say for each pair what differs: \
                 sharpness, aliasing, shadows, reflections, ghosting, missing objects. Captures need the player's permission (Settings › AI agents); \
                 if refused, say so and stop. {RULES}"))
        }
        "optimize_for_60" => {
            let game = arg(params, "game")?;
            ("Optimize a game for 60 fps", format!(
                "Bring game {game} to 60 frames a second on this PC with the least loss in the picture. Read get_status, get_config and \
                 get_game_settings, then get_recommendations and estimate_vram (try the settings you consider: a card over its budget stutters). \
                 Measure before you propose: bench_plan, then bench_start on the recommendation and on your candidates, one setting at a time, \
                 and compare_results and compare_shots. Report the frame rate and the 1% low of each, with the noise. Apply only what I agree to \
                 (apply_recommendations or set_game_settings). {RULES} {CONSENT}"))
        }
        "find_stutter" => {
            let game = arg(params, "game")?;
            ("Find the stutter", format!(
                "Find what makes game {game} stutter on this PC. Read get_status and shader_cache_status: shaders not prepared compile while \
                 playing (prep_start fixes it). While the game runs, read get_live_stats a few times: limited_by, the processor's and the card's \
                 time a frame, graphics memory against its budget, shaders compiling. Read get_frames of its last runs (list_results) for the \
                 stutters over 50 and 100 ms, their zone and phase, the card's clocks and the driver's load; then get_pc_checks and get_logs \
                 (engine). Say what stutters, when, and why, then the fix, most likely first. {RULES} {CONSENT}"))
        }
        "compare_runs" => {
            let (a, b) = (arg(params, "a")?, arg(params, "b")?);
            ("Compare two runs", format!(
                "Compare runs {a} and {b}. compare_results first: if they are not comparable, say why and stop. Then get_frames of each for the \
                 frame times and stutters, and compare_shots for the picture. Say which is faster beyond the noise, which is smoother, and what \
                 differs in the picture. {RULES} {CONSENT}"))
        }
        "diagnose_crash" => {
            let which = match &params["arguments"]["id"] {
                Value::Null => "the newest crash (list_crashes, then get_crash)".to_string(),
                Value::String(id) if id.is_empty() => "the newest crash (list_crashes, then get_crash)".to_string(),
                Value::String(id) if super::sandbox::crash_id(id) => format!("the crash {id} (get_crash)"),
                _ => return Err((-32602, "id: a crash report's id, crash:<name>".to_string())),
            };
            ("Diagnose a crash", format!(
                "Diagnose {which}. Read its cause, module, exit and summary, then get_logs with source engine for what happened before it, \
                 and get_pc_checks for this PC's state (driver, memory, page file). Say the cause in one sentence and the fix, most likely first; \
                 say when the report alone cannot tell. {RULES} {CONSENT}"))
        }
        "check_this_pc" => ("Check this PC", format!(
            "Check this PC for Indica: get_pc_checks, then get_config. List what to fix, most important first (fail before warn), each \
             with its value and its fix; say what is fine in one line. {RULES} {CONSENT}")),
        other => return Err((-32602, format!("unknown prompt: {other}"))),
    };
    Ok(json!({"description": description, "messages": [{"role": "user", "content": {"type": "text", "text": text}}]}))
}
