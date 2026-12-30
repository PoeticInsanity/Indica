// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};

use coroq_hle::mfg_unlocker::{self as unlocker, Outcome};
use coroq_hle::settings::DlssFgAtStart;
use windows_sys::Win32::System::LibraryLoader::{LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};

const FOLDER: &str = "mfg-unlocker";
const NOTHING: &str = "nothing";
const ALONE: u32 = 0;
const STILL_READ: u32 = 1;

struct Release {
    version: &'static str,
    dll: &'static str,
    size: u64,
    sha256: &'static str,
    settings: &'static str,
    quiet: &'static [(&'static str, &'static str, u32)],
}

static QUIET: [(&str, &str, u32); 7] = [
    ("Overlay", "ToggleKey", 135),
    ("Overlay", "FirstLaunchMenuShown", 1),
    ("Diagnostics", "Logging", 0),
    ("Compatibility", "GpuNameOverride", 0),
    ("SceneFeed", "Enabled", 0),
    ("SceneFeed", "Discovery", 0),
    ("FromSoftware", "FpsUnlock", 0),
];

static OLDER: Release = Release {
    version: unlocker::RELEASES[0],
    dll: r"mfg-unlocker\MFGUnlocker.dll",
    size: 15_880_704,
    sha256: "ae31d1d40ad47c017e7a61c94b40ee828475ebc544bf4a84711c70b7fa46db7c",
    settings: "RTX40MFG-UI.ini",
    quiet: QUIET.split_at(4).0,
};

static NEWER: Release = Release {
    version: unlocker::RELEASES[1],
    dll: r"mfg-unlocker-1.8.1\MFGUnlocker.dll",
    size: 18_609_664,
    sha256: "9e2173a119684b0352f3390cd762905239ffcc23ad52b1011949700c5d1e8fa7",
    settings: r"mfg-unlocker\RTX40MFG-UI.ini",
    quiet: &QUIET,
};

#[derive(Default)]
struct Asked {
    off: bool,
    on: bool,
    force: bool,
    release: Option<&'static Release>,
    own: bool,
}

fn release_by(version: &str) -> Option<&'static Release> {
    [&OLDER, &NEWER].into_iter().find(|release| release.version == version)
}

fn asked_by(value: Option<&str>) -> Asked {
    let mut asked = Asked::default();
    for word in value.unwrap_or_default().split(',').map(|word| word.trim().to_ascii_lowercase()) {
        match word.as_str() {
            "" => {}
            "1" | "on" | "true" | "yes" => asked.on = true,
            "0" | "off" | "false" | "no" => asked.off = true,
            "force" => asked.force = true,
            other => match release_by(other) {
                Some(release) => asked.release = Some(release),
                None => tracing::warn!(
                    "mfg unlocker: {other} in {} is not 0, 1, force, {} or {}: ignored",
                    unlocker::SWITCH,
                    OLDER.version,
                    NEWER.version
                ),
            },
        }
    }
    asked
}

fn asked_with(value: Option<&str>, release: Option<&str>) -> Asked {
    let mut asked = asked_by(value);
    asked.own = asked.release.is_none() && release.is_some_and(|word| word.trim() == unlocker::OWN);
    asked.release = asked.release.or_else(|| unlocker::release_named(release?).and_then(release_by));
    asked
}

fn own_for<'a>(tier: &str, forced: bool, file: Option<&'a Path>) -> Result<&'a Path, &'static str> {
    if !forced && !matches!(tier, "rtx20" | "rtx30" | "rtx40" | "rtx50") {
        return Err("for an RTX 20 or newer only");
    }
    file.filter(|file| file.is_absolute()).ok_or("not given to the engine")
}

fn asked() -> Asked {
    let said = |name: &str| std::env::var(name).ok();
    asked_with(said(unlocker::SWITCH).as_deref(), said(unlocker::RELEASE_SWITCH).as_deref())
}

fn release_for(tier: &str, asked: Option<&'static Release>, there: impl Fn(&Release) -> bool) -> &'static Release {
    asked.unwrap_or(if tier != "rtx40" && there(&NEWER) { &NEWER } else { &OLDER })
}

fn instead_of(tier: &str, release: &Release, there: impl Fn(&Release) -> bool) -> Option<&'static str> {
    Some(release_for(tier, None, there).version).filter(|&usual| usual != release.version)
}

fn usual_on(tier: &str, forced: bool, there: impl Fn(&Release) -> bool) -> &'static str {
    if tier == "rtx50" && !forced { NOTHING } else { release_for(tier, None, there).version }
}

fn kept_off_an_rtx_50(own: bool, streamline: bool) -> Option<(&'static str, &'static str)> {
    match (own, streamline) {
        (false, _) => Some(("rtx50_native", "an RTX 50 runs multi frame generation natively: nothing to unlock")),
        (true, true) => Some((
            "rtx50_streamline",
            "Streamline presents what DLSS generates in this start (COROQ_FG_STREAMLINE=1), without the player's own file",
        )),
        (true, false) => None,
    }
}

static STAGE: AtomicU8 = AtomicU8::new(0);

fn report_section() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| coroq_loader::report::add_section("mfg unlocker", report));
}

pub(super) fn load() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(load_now);
}

fn load_now() {
    report_section();
    if let Some(o) = unlocker::outcome().filter(|o| o.loaded) {
        println!(
            "mfg unlocker   loaded before the host device: {} (unofficial) on this {} ({}); {}",
            unlocker::name(),
            o.tier,
            o.reason_id,
            unlocker::route().map_or_else(|| "no route".to_owned(), |r| r.line())
        );
        return;
    }
    let tier = unlocker::family();
    let outcome = match decide(tier) {
        Err(outcome) => outcome,
        Ok(forced) => load_checked(tier, forced.then_some("COROQ_MFG_UNLOCKER=force")),
    };
    if outcome.loaded {
        println!(
            "mfg unlocker   loaded: {} (unofficial) on this {tier}; {}",
            unlocker::name(),
            if outcome.tier == "rtx40" {
                format!("DLSS frame generation offered up to {}x", unlocker::MOST_GENERATED + 1)
            } else if unlocker::version() == unlocker::OWN {
                format!("{} (the multiples offered stay those NVIDIA's library gives)", outcome.reason)
            } else {
                format!("{} (it lifts nothing on this card)", outcome.reason)
            }
        );
    } else {
        println!("mfg unlocker   not loaded ({}): {}", outcome.reason_id, outcome.reason);
    }
    unlocker::set_outcome(outcome);
    STAGE.store(2, Relaxed);
}

fn decide(tier: &'static str) -> Result<bool, Outcome> {
    let no = |reason_id: &'static str, reason: String| Err(Outcome { loaded: false, reason_id, reason, tier });
    let asked = asked();
    if asked.off {
        return no("off_by_env", "COROQ_MFG_UNLOCKER=0".into());
    }
    if asked.force {
        return Ok(true);
    }
    if tier == "rtx50" {
        let streamline = unlocker::route_native() && unlocker::route_taken();
        return kept_off_an_rtx_50(asked.own, streamline).map_or(Ok(false), |(id, reason)| no(id, reason.into()));
    }
    if let Some(reason) = off_by_player(tier, unlocker::setting_given().or(asked.on.then_some(true))) {
        return no("off_by_player", reason.into());
    }
    match tier {
        "rtx40" if unlocker::route_native() && unlocker::route_taken() => no(
            "rtx40_streamline",
            "Streamline presents what DLSS generates in this start, at the 2x an RTX 40 makes without it \
             (COROQ_FG_STREAMLINE=1)"
                .into(),
        ),
        "rtx40" => Ok(false),
        "rtx30" | "rtx20" => no(
            if tier == "rtx30" { "rtx30_no_streamline" } else { "rtx20_no_streamline" },
            format!(
                "on an {} its frame generation route opens only inside Streamline's start-up, before the host device: \
                 it is loaded there only where the player turns on DLSS frame generation on an RTX 20 or 30 \
                 (graphics.json dlss_fg_rtx2030), and the route was not taken in this run",
                if tier == "rtx30" { "RTX 30" } else { "RTX 20" }
            ),
        ),
        "unknown" => no("unknown_card", "the card's family is not known".into()),
        other => no("no_target", format!("no NVIDIA RTX card it targets on this PC ({other})")),
    }
}

fn off_by_player(tier: &str, given: Option<bool>) -> Option<&'static str> {
    match (tier, given) {
        (_, Some(false)) => Some("not ticked in the launcher (graphics.json mfg_unlocker false)"),
        ("rtx40", None) => Some("not ticked in the launcher (graphics.json has no mfg_unlocker, and none is not ticked)"),
        _ => None,
    }
}

fn load_checked(tier: &'static str, forced_by: Option<&'static str>) -> Outcome {
    let Some(home) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) else {
        let reason = "the engine's own folder is not known".into();
        return Outcome { loaded: false, reason_id: "files_missing", reason, tier };
    };
    let there = |release: &Release| home.join(release.dll).is_file();
    let asked = asked();
    if asked.own {
        let usual = usual_on(tier, forced_by.is_some(), there);
        match own_for(tier, forced_by.is_some(), unlocker::own_file()) {
            Ok(file) => {
                control_files();
                capture_lines();
                return load_own(tier, forced_by, &home, file, usual);
            }
            Err(why) if usual == NOTHING => return own_not_loaded(tier, format!("the player's own file is {why}"), usual),
            Err(why) => println!("mfg unlocker   the player's own file is {why}: MFG Unlocker {usual} is taken"),
        }
    }
    let release = release_for(tier, asked.release, there);
    let instead = instead_of(tier, release, there);
    unlocker::set_version(release.version);
    let outcome = load_release(tier, forced_by, &home, release, instead);
    if let Some(usual) = instead.filter(|_| !outcome.loaded) {
        println!(
            "mfg unlocker   MFG Unlocker {}, chosen instead of {usual}, was not loaded ({})",
            release.version, outcome.reason_id
        );
    }
    outcome
}

fn own_not_loaded(tier: &'static str, reason: String, usual: &str) -> Outcome {
    unlocker::set_version(unlocker::OWN);
    let outcome = Outcome { loaded: false, reason_id: "own_unread", reason, tier };
    say_own_not_loaded(&outcome, usual);
    outcome
}

fn say_own_not_loaded(outcome: &Outcome, usual: &str) {
    println!(
        "mfg unlocker   the player's own file, chosen instead of {usual}, was not loaded ({})",
        outcome.reason_id
    );
}

fn load_own(tier: &'static str, forced_by: Option<&'static str>, home: &Path, file: &Path, usual: &str) -> Outcome {
    unlocker::set_version(unlocker::OWN);
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let outcome = match std::fs::read(file) {
        Err(e) => return own_not_loaded(tier, format!("{name}, the player's own file, cannot be read ({e})"), usual),
        Ok(bytes) => {
            println!(
                "mfg unlocker   loading the player's own file (unofficial) on this {tier}{}, chosen instead of {usual}: \
                 {name}, {} bytes, sha256 {}, not checked by the engine",
                forced_by.map_or_else(String::new, |by| format!(" ({by})")),
                bytes.len(),
                sha256(&bytes).as_deref().unwrap_or("not computed")
            );
            drop(bytes);
            let _shipped_settings = [&OLDER, &NEWER].map(|release| held(&home.join(release.settings), STILL_READ));
            loaded_from(file, &name, forced_by, tier)
        }
    };
    if !outcome.loaded {
        say_own_not_loaded(&outcome, usual);
    }
    outcome
}

fn loaded_from(dll: &Path, name: &str, forced_by: Option<&'static str>, tier: &'static str) -> Outcome {
    STAGE.store(1, Relaxed);
    let loaded = crate::mods::load_library(dll, |wide| unsafe {
        LoadLibraryExW(wide, std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH)
    });
    drain();
    let (loaded, reason_id, reason) = match (loaded, forced_by) {
        (Ok(_), Some(by)) => (true, "forced", format!("{by} on this {tier}")),
        (Ok(_), None) => (true, "loaded", format!("loaded on this {tier}")),
        (Err(e), _) => (false, "load_failed", format!("LoadLibrary refused {name}: {e}")),
    };
    Outcome { loaded, reason_id, reason, tier }
}

fn load_release(
    tier: &'static str,
    forced_by: Option<&'static str>,
    home: &Path,
    release: &Release,
    instead: Option<&str>,
) -> Outcome {
    let no = |reason_id: &'static str, reason: String| Outcome { loaded: false, reason_id, reason, tier };
    let dll = home.join(release.dll);
    let bytes = match std::fs::read(&dll) {
        Ok(bytes) => bytes,
        Err(e) => return no("files_missing", format!("{} is not there ({e})", release.dll)),
    };
    let digest = sha256(&bytes);
    if bytes.len() as u64 != release.size || digest.as_deref() != Some(release.sha256) {
        return no(
            "files_changed",
            format!(
                "{} is not the {} release's ({} bytes, sha256 {}; expected {} bytes, {}...)",
                release.dll,
                release.version,
                bytes.len(),
                digest.as_deref().map_or("not computed", |d| &d[..16]),
                release.size,
                &release.sha256[..16]
            ),
        );
    }
    drop(bytes);
    let text = match std::fs::read_to_string(home.join(release.settings)) {
        Ok(text) => text,
        Err(e) => return no("files_missing", format!("{} is not there ({e})", release.settings)),
    };
    let wrong = not_quiet(&text, release.quiet);
    if !wrong.is_empty() {
        return no("settings_changed", format!("{} does not hold {wrong}", release.settings));
    }
    control_files();
    capture_lines();
    println!(
        "mfg unlocker   loading MFG Unlocker {} (unofficial) on this {tier}{}{}: {} (sha256 {}...), its menu on F24, no log \
         file of its own",
        release.version,
        forced_by.map_or_else(String::new, |by| format!(" ({by})")),
        instead.map_or_else(String::new, |usual| format!(", chosen instead of {usual}")),
        release.dll,
        &release.sha256[..16]
    );
    let _older_settings = (release.settings != OLDER.settings).then(|| held(&home.join(OLDER.settings), ALONE));
    loaded_from(&dll, release.dll, forced_by, tier)
}

pub(super) fn before_device() {
    report_section();
    coroq_hle::settings::read_route_setting();
    let route = decide_route();
    println!("mfg unlocker   {}", route.line());
    unlocker::set_route(route);
}

struct Start {
    too_late: bool,
    frame_warp: bool,
    xess: bool,
    generation: Option<DlssFgAtStart>,
    more_than_2x: bool,
    missing: Option<PathBuf>,
}

impl Start {
    fn now() -> Start {
        Start {
            too_late: unlocker::host_device_made(),
            frame_warp: coroq_hle::settings::frame_warp_at_start(),
            xess: coroq_hle::settings::xess_at_start(),
            generation: coroq_hle::settings::dlss_fg_at_start(),
            more_than_2x: coroq_hle::settings::more_than_2x_at_start(),
            missing: streamline_missing(),
        }
    }

    fn keeps_streamline_out(&self, tier: &str) -> Option<(&'static str, String)> {
        let why = |reason_id: &'static str, reason: &str| Some((reason_id, reason.to_owned()));
        if self.too_late {
            return why("too_late", "the host device was made before the route was decided: Streamline must start before it");
        }
        if self.frame_warp {
            return why("frame_warp", "Frame Warp is on, and warps only what the engine presents");
        }
        if self.xess {
            return why("xess_chosen", "XeSS frame generation was chosen for this start, with its own swap chain");
        }
        match self.generation {
            Some(DlssFgAtStart::Asked) => {}
            Some(DlssFgAtStart::OtherGenerator) => {
                return why("fsr_chosen", "FSR frame generation was chosen for this start");
            }
            Some(DlssFgAtStart::Off) | None => return why("fg_off_at_start", "frame generation is off at this start"),
        }
        if tier == "rtx40" && self.more_than_2x {
            return why("rtx40_beyond_2x", "more than 2x is asked, which an RTX 40 makes with MFG Unlocker only");
        }
        let folder = self.missing.as_ref()?;
        Some(("no_interposer", format!("no sl.interposer.dll in {}", folder.display())))
    }
}

fn streamline_asked_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

fn native_route(tier: &'static str, start: &Start) -> Option<unlocker::Route> {
    if !matches!(tier, "rtx50" | "rtx40") {
        return None;
    }
    let (state, (reason_id, reason)) = match start.keeps_streamline_out(tier) {
        Some(why) => (unlocker::RouteState::Off, why),
        None => (unlocker::RouteState::Taken, ("on", "COROQ_FG_STREAMLINE=1; without MFG Unlocker".to_owned())),
    };
    Some(unlocker::Route { state, reason_id, reason, tier, native: true, sl_result: None, step: None })
}

fn decide_route() -> unlocker::Route {
    if streamline_asked_by(std::env::var(unlocker::STREAMLINE_SWITCH).ok().as_deref()) {
        let start = Start::now();
        let route = native_route(unlocker::family_before_device(), &start);
        unlocker::opened_card_let_go();
        if let Some(route) = route {
            return route;
        }
    }
    decide_unlocked_route()
}

fn decide_unlocked_route() -> unlocker::Route {
    use unlocker::{Route, RouteState};
    let off = |reason_id: &'static str, reason: String, tier: &'static str| Route {
        state: RouteState::Off,
        reason_id,
        reason,
        tier,
        native: false,
        sl_result: None,
        step: None,
    };
    let word = std::env::var("COROQ_DLSS_FG_RTX2030").map(|v| v.trim().to_ascii_lowercase()).unwrap_or_default();
    let forced = match word.as_str() {
        "0" | "off" | "false" | "no" => return off("off_by_env", "COROQ_DLSS_FG_RTX2030=0".into(), "not_checked"),
        "force" => true,
        "1" | "on" | "true" | "yes" => false,
        other => {
            if !other.is_empty() {
                tracing::warn!("mfg unlocker: COROQ_DLSS_FG_RTX2030={other} is not 0, 1 or force: ignored");
            }
            if !unlocker::route_setting() {
                if let Some(cause) = unlocker::route_fallback() {
                    return off(
                        "off_after_failed_start",
                        format!(
                            "turned off by the launcher: the last start with it stopped {} \
                             (COROQ_DLSS_ROUTE_FALLBACK={cause}); on again in the launcher or the menu",
                            if cause == "entering_world" { "as it entered the world" } else { "before the world" }
                        ),
                        "not_checked",
                    );
                }
                return off(
                    "off_by_player",
                    "turned off by the player (graphics.json dlss_fg_rtx2030 false; on by default)".into(),
                    "not_checked",
                );
            }
            false
        }
    };
    if asked().off {
        return off("off_by_env", "COROQ_MFG_UNLOCKER=0".into(), "not_checked");
    }
    if !forced && coroq_hle::settings::frame_warp_at_start() {
        return off(
            "frame_warp",
            "Frame Warp is on: frame generation stays on the engine's presenter, which warps every picture it shows, so \
             neither Streamline nor MFG Unlocker is loaded"
                .into(),
            "not_checked",
        );
    }
    if unlocker::host_device_made() {
        return off(
            "too_late",
            "the host device was made before the route was decided: Streamline must start before it".into(),
            "not_checked",
        );
    }
    let tier = unlocker::family_before_device();
    if !forced && !matches!(tier, "rtx30" | "rtx20") {
        return off("no_target", format!("an RTX 20 or 30 takes it; this card is {tier}"), tier);
    }
    unlocker::opened_card_let_go();
    if !forced && coroq_hle::settings::xess_at_start() {
        return off(
            "xess_chosen",
            "XeSS frame generation was chosen for this start: its swap chain takes the place of Streamline's, so \
             neither Streamline nor MFG Unlocker is loaded beside it"
                .into(),
            tier,
        );
    }
    if !forced && !preload_asked() {
        match coroq_hle::settings::dlss_fg_at_start() {
            Some(DlssFgAtStart::Off) => {
                return off(
                    "fg_off_at_start",
                    "frame generation is off at this start: neither Streamline nor MFG Unlocker is loaded, and DLSS frame \
                     generation on this card is taken at the next start with it on (COROQ_SL_PRELOAD=1 loads them anyway)"
                        .into(),
                    tier,
                );
            }
            Some(DlssFgAtStart::OtherGenerator) => {
                return off(
                    "fsr_chosen",
                    "FSR frame generation was chosen for this start: it runs on the engine's presenter, so neither \
                     Streamline nor MFG Unlocker is loaded beside it (COROQ_SL_PRELOAD=1 loads them anyway)"
                        .into(),
                    tier,
                );
            }
            Some(DlssFgAtStart::Asked) | None => {}
        }
        if let Some(folder) = streamline_missing() {
            return Route {
                state: RouteState::Failed,
                reason_id: "streamline_refused",
                reason: format!(
                    "Streamline: no sl.interposer.dll in {}: MFG Unlocker is not loaded without it",
                    folder.display()
                ),
                tier,
                native: false,
                sl_result: None,
                step: Some(unlocker::Step::NoInterposer),
            };
        }
    }
    if !forced && let Some(path) = foreign_ngx_hook().filter(|path| !picked_itself(path)) {
        return off(
            "third_party_ngx",
            format!(
                "{} is loaded from the engine's folder: a third-party package that takes NGX for frame generation on \
                 these cards; MFG Unlocker is not loaded beside it (the two crash together). Nothing needs installing \
                 for this route: without that file, the files shipped with the engine are used",
                path.display()
            ),
            tier,
        );
    }
    let outcome = load_checked(tier, forced.then_some("COROQ_DLSS_FG_RTX2030=force"));
    if !outcome.loaded {
        return Route {
            state: RouteState::Failed,
            reason_id: unlocker_reason(outcome.reason_id),
            reason: format!("MFG Unlocker not loaded: {}", outcome.reason),
            tier,
            native: false,
            sl_result: None,
            step: None,
        };
    }
    unlocker::set_outcome(Outcome {
        loaded: true,
        reason_id: if forced { "rtx2030_route_forced" } else { "rtx2030_route" },
        reason: format!(
            "loaded before the host device for DLSS frame generation on this {tier}{}",
            if forced { " (COROQ_DLSS_FG_RTX2030=force)" } else { "" }
        ),
        tier,
    });
    STAGE.store(2, Relaxed);
    Route {
        state: RouteState::Taken,
        reason_id: if forced { "forced" } else { "on" },
        reason: format!(
            "{} loaded before the host device{}; Streamline starts with it",
            unlocker::name(),
            if forced { " (COROQ_DLSS_FG_RTX2030=force)" } else { "" }
        ),
        tier,
        native: false,
        sl_result: None,
        step: None,
    }
}

fn preload_asked() -> bool {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = preload_by(std::env::var("COROQ_SL_PRELOAD").ok().as_deref());
        if asked {
            println!(
                "mfg unlocker   Streamline and MFG Unlocker loaded on an RTX 20 or 30 whatever frame generation this start \
                 asks for (COROQ_SL_PRELOAD=1)"
            );
        }
        asked
    })
}

fn preload_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn streamline_folder() -> Option<PathBuf> {
    let folder = match std::env::var_os("COROQ_STREAMLINE_DIR").filter(|v| !v.is_empty()) {
        Some(folder) => PathBuf::from(folder),
        None => std::env::current_exe().ok()?.parent()?.join("streamline"),
    };
    Some(std::path::absolute(&folder).unwrap_or(folder))
}

fn streamline_missing() -> Option<PathBuf> {
    let folder = streamline_folder()?;
    (!folder.join("sl.interposer.dll").is_file()).then_some(folder)
}

fn foreign_ngx_hook() -> Option<PathBuf> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
    let name: Vec<u16> = "version.dll\0".encode_utf16().collect();
    let module = unsafe { GetModuleHandleW(name.as_ptr()) };
    if module.is_null() {
        return None;
    }
    let mut buffer = [0u16; 1024];
    let length = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return None;
    }
    let path = PathBuf::from(String::from_utf16_lossy(&buffer[..length]));
    let folder = std::env::current_exe().ok()?.parent()?.to_path_buf();
    in_folder(&path, &folder).then_some(path)
}

fn picked_itself(module: &Path) -> bool {
    asked().own && unlocker::own_file().is_some_and(|own| own.as_os_str().eq_ignore_ascii_case(module.as_os_str()))
}

fn in_folder(module: &Path, folder: &Path) -> bool {
    module.parent().is_some_and(|parent| parent.as_os_str().eq_ignore_ascii_case(folder.as_os_str()))
}

fn unlocker_reason(reason_id: &str) -> &'static str {
    match reason_id {
        "files_missing" => "unlocker_files_missing",
        "files_changed" => "unlocker_files_changed",
        "settings_changed" => "unlocker_settings_changed",
        "load_failed" => "unlocker_load_failed",
        _ => "unlocker_not_loaded",
    }
}

pub(super) fn lets_ngx_start_beside(with_it: bool) -> bool {
    !unlocker::route_taken() && beside_by(unlocker::outcome(), with_it)
}

fn beside_by(found: Option<&Outcome>, with_it: bool) -> bool {
    found.is_none_or(|found| !found.loaded || (with_it && found.tier == "rtx40"))
}

pub(super) fn super_resolution_checked(prepared: &Result<String, String>) -> Result<(), String> {
    let loaded_early =
        unlocker::outcome().is_some_and(|o| o.loaded && matches!(o.reason_id, "rtx2030_route" | "rtx2030_route_forced"));
    if !loaded_early {
        return Ok(());
    }
    let failed = match prepared {
        Err(why) => Some(format!("DLSS Super Resolution did not start with it: {why}")),
        Ok(_) => match coroq_hle::dlss::probe_feature() {
            Ok(line) => {
                println!("mfg unlocker   DLSS Super Resolution works with it: {line}");
                None
            }
            Err(why) => Some(format!("DLSS Super Resolution made no feature with it: {why}")),
        },
    };
    let Some(why) = failed else { return Ok(()) };
    println!("mfg unlocker   {why}: DLSS frame generation on this RTX 20 or 30 let go for this run");
    unlocker::route_let_go("sr_failed", why.clone());
    Err(why)
}

fn control_files() {
    let folder = coroq_hle::settings::graphics_folder().join(FOLDER);
    for (name, file) in [("RTX_MFG_CONFIG_PATH", "RTXMFG-Universal.json"), ("RTX_MFG_STATUS_PATH", "RTXMFG-Universal.status.json")] {
        let path = std::env::var_os(name).filter(|p| !p.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
            let path = folder.join(file);
            unsafe { std::env::set_var(name, &path) };
            path
        });
        if let Some(parent) = path.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            tracing::warn!("mfg unlocker: its folder {} not made ({e}): its {file} is not kept", parent.display());
        }
    }
}

fn not_quiet(text: &str, quiet: &[(&str, &str, u32)]) -> String {
    let wrong = quiet.iter().filter(|(section, key, value)| ini_value(text, section, key) != Some(*value));
    wrong.map(|(section, key, value)| format!("[{section}] {key}={value}")).collect::<Vec<_>>().join(", ")
}

fn held(file: &Path, shared: u32) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let wait = std::time::Duration::from_millis(50);
    let open = || std::fs::OpenOptions::new().read(true).share_mode(shared).open(file);
    (0..20).find_map(|_| match open() {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            std::thread::sleep(wait);
            None
        }
        found => Some(found.ok()),
    })?
}

fn ini_value(text: &str, section: &str, key: &str) -> Option<u32> {
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with(';') || line.starts_with('#') || line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name.trim().eq_ignore_ascii_case(section);
            continue;
        }
        if inside
            && let Some((k, v)) = line.split_once('=')
            && k.trim().eq_ignore_ascii_case(key)
        {
            return v.trim().parse().ok();
        }
    }
    None
}

fn sha256(bytes: &[u8]) -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut out = [0u8; 32];
    let len = u32::try_from(bytes.len()).ok()?;
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, bytes.as_ptr(), len, out.as_mut_ptr(), 32) };
    (status == 0).then(|| out.iter().map(|b| format!("{b:02x}")).collect())
}

fn report() -> String {
    match STAGE.load(Relaxed) {
        1 => format!("loading {} (its DllMain had not returned)", unlocker::name()),
        _ => unlocker::report_line(),
    }
}

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static PRINTED: AtomicU32 = AtomicU32::new(0);
const MOST_LINES: u32 = 5000;
const MOST_CHARS: usize = 2000;

thread_local! {
    static PENDING: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn capture_lines() {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    const WIDE_TEXT: i32 = 0x4001_000A;
    unsafe extern "system" fn on_text(info: *mut EXCEPTION_POINTERS) -> i32 {
        let text = unsafe {
            let r = &*(*info).ExceptionRecord;
            if r.ExceptionCode != WIDE_TEXT || r.NumberParameters < 2 {
                return EXCEPTION_CONTINUE_SEARCH;
            }
            let (len, at) = (r.ExceptionInformation[0], r.ExceptionInformation[1] as *const u16);
            if at.is_null() || len == 0 || len > 1 << 16 {
                return EXCEPTION_CONTINUE_SEARCH;
            }
            let units = std::slice::from_raw_parts(at, len - 1);
            let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            String::from_utf16_lossy(&units[..end])
        };
        take(text);
        EXCEPTION_CONTINUE_SEARCH
    }
    let handle = unsafe { AddVectoredExceptionHandler(0, Some(on_text)) };
    if handle.is_null() {
        tracing::warn!("mfg unlocker: its lines are not copied into the session log (no vectored handler)");
        return;
    }
    let spawned = std::thread::Builder::new().name("coroq-mfg-lines".into()).spawn(|| {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            drain();
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("mfg unlocker: its lines' thread not started ({e})");
    }
}

fn take(text: String) {
    let _ = PENDING.try_with(|pending| {
        let Ok(mut pending) = pending.try_borrow_mut() else { return };
        if let Some(rest) = text.strip_prefix("[MfgUnlock] ") {
            *pending = Some(rest.to_owned());
        } else if let Some(rest) = text.strip_prefix("[RTXMFG single] ") {
            *pending = Some(format!("single: {rest}"));
        } else if let Some(line) = pending.as_mut() {
            line.push_str(&text);
        } else {
            return;
        }
        if !pending.as_ref().is_some_and(|line| line.ends_with('\n')) {
            return;
        }
        let mut done = pending.take().unwrap_or_default().trim_end().to_owned();
        if done.len() > MOST_CHARS {
            let mut cut = MOST_CHARS;
            while !done.is_char_boundary(cut) {
                cut -= 1;
            }
            done.truncate(cut);
        }
        if let Ok(mut lines) = LINES.try_lock() {
            lines.push(done);
        }
    });
}

fn drain() {
    let lines = std::mem::take(&mut *LINES.lock().unwrap_or_else(|e| e.into_inner()));
    for line in lines {
        match PRINTED.fetch_add(1, Relaxed) {
            n if n < MOST_LINES => tracing::info!("MFG Unlocker: {line}"),
            MOST_LINES => tracing::info!("MFG Unlocker: {MOST_LINES} lines copied; its next ones are not"),
            _ => {}
        }
    }
}

#[cfg(test)]
mod release_tests {
    use super::{
        ALONE, NEWER, OLDER, Release, STILL_READ, asked_by, asked_with, held, instead_of, kept_off_an_rtx_50, not_quiet,
        off_by_player, own_for, release_for, usual_on,
    };
    use std::path::Path;

    const CARDS: [&str; 7] = ["rtx20", "rtx30", "rtx40", "rtx50", "nvidia", "amd", "unknown"];

    #[test]
    fn an_rtx_40_keeps_the_older_release_until_the_newer_one_is_asked_for() {
        let there = |_: &Release| true;
        let taken = |asked: Option<&str>| CARDS.map(|tier| release_for(tier, asked_by(asked).release, there).version);
        for same in [None, Some(""), Some("1"), Some("force"), Some("1.9")] {
            assert_eq!(taken(same), ["1.8.1", "1.8.1", "1.7.3", "1.8.1", "1.8.1", "1.8.1", "1.8.1"], "{same:?}");
        }
        for release in ["1.7.3", "1.8.1"] {
            assert_eq!(taken(Some(release)), [release; 7]);
            assert_eq!(taken(Some(&format!(" Force, {release} "))), [release; 7]);
        }
    }

    #[test]
    fn an_rtx_40_loads_it_only_where_its_box_is_ticked() {
        let kept_off = |given| CARDS.map(|tier| off_by_player(tier, given).is_some());
        assert_eq!(kept_off(Some(true)), [false; 7]);
        assert_eq!(kept_off(Some(false)), [true; 7]);
        assert_eq!(kept_off(None), CARDS.map(|tier| tier == "rtx40"));
        for (value, on) in [(None, false), (Some(""), false), (Some("1.7.3"), false), (Some("1"), true), (Some("on, 1.8.1"), true)] {
            assert_eq!(asked_by(value).on, on, "{value:?}");
        }
    }

    #[test]
    fn a_package_without_the_newer_release_goes_on_with_the_older_one() {
        let older_only = |release: &Release| release.version == OLDER.version;
        assert_eq!(CARDS.map(|tier| release_for(tier, None, older_only).version), [OLDER.version; 7]);
        assert_eq!(release_for("rtx30", Some(&NEWER), older_only).version, NEWER.version);
    }

    #[test]
    fn a_release_that_is_named_does_not_load_it_where_it_has_nothing_to_do() {
        let words = |value: &str| {
            let asked = asked_by(Some(value));
            (asked.off, asked.force, asked.release.map(|release| release.version))
        };
        assert_eq!(words("1.7.3"), (false, false, Some("1.7.3")));
        assert_eq!(words("force,1.7.3"), (false, true, Some("1.7.3")));
        assert_eq!(words("OFF"), (true, false, None));
        assert_eq!(words("0"), (true, false, None));
        assert_eq!(words("force"), (false, true, None));
        assert_eq!(words("yes"), (false, false, None));
    }

    #[test]
    fn the_release_of_the_settings_is_taken_unless_the_variable_names_one() {
        let taken = |value: Option<&str>, release: Option<&str>| {
            let asked = asked_with(value, release);
            (asked.off, asked.force, asked.release.map(|release| release.version))
        };
        for release in ["1.7.3", "1.8.1"] {
            for value in [None, Some(""), Some("1")] {
                assert_eq!(taken(value, Some(release)), (false, false, Some(release)), "{value:?}");
            }
            assert_eq!(taken(Some("force"), Some(release)), (false, true, Some(release)));
            assert_eq!(taken(Some("0"), Some(release)), (true, false, Some(release)));
            assert_eq!(taken(Some(release), Some("1.7.3")).2, Some(release));
            assert_eq!(taken(Some(release), Some("1.8.1")).2, Some(release));
        }
        for unknown in [None, Some(""), Some("auto"), Some("1"), Some("1.9.0"), Some("own")] {
            assert_eq!(taken(None, unknown), (false, false, None), "{unknown:?}");
        }
    }

    #[test]
    fn the_players_own_file_is_taken_on_every_rtx_card_unless_a_release_is_named_by_hand() {
        let own = |value: Option<&str>, picked: Option<&str>| asked_with(value, picked).own;
        assert!(own(None, Some("own")) && own(Some("1"), Some(" own ")) && own(Some("force"), Some("own")));
        assert!(!own(Some("1.8.1"), Some("own")) && !own(Some("own"), None));
        for picked in [None, Some("auto"), Some("1.7.3"), Some("1.8.1")] {
            assert!(!own(None, picked), "{picked:?}");
        }
        let file = Some(Path::new(r"C:\mine\version.dll"));
        assert_eq!(CARDS.map(|tier| own_for(tier, false, file).is_ok()), [true, true, true, true, false, false, false]);
        assert!(CARDS.iter().all(|tier| own_for(tier, true, file) == Ok(file.unwrap())));
        for missing in [None, Some(Path::new("")), Some(Path::new("version.dll"))] {
            assert!(CARDS.iter().all(|tier| own_for(tier, false, missing).is_err()), "{missing:?}");
        }
    }

    #[test]
    fn an_rtx_50_loads_the_players_own_file_and_nothing_else() {
        assert_eq!(kept_off_an_rtx_50(true, false), None);
        assert_eq!(kept_off_an_rtx_50(false, false).unwrap().0, "rtx50_native");
        assert_eq!(kept_off_an_rtx_50(false, true).unwrap().0, "rtx50_native");
        assert_eq!(kept_off_an_rtx_50(true, true).unwrap().0, "rtx50_streamline");
        let there = |_: &Release| true;
        assert_eq!(CARDS.map(|tier| usual_on(tier, false, there)), ["1.8.1", "1.8.1", "1.7.3", "nothing", "1.8.1", "1.8.1", "1.8.1"]);
        assert_eq!(usual_on("rtx50", true, there), "1.8.1");
        let gone = super::own_not_loaded("rtx50", "the player's own file is not given to the engine".into(), "nothing");
        assert_eq!((gone.loaded, gone.reason_id, gone.tier), (false, "own_unread", "rtx50"));
    }

    #[test]
    fn a_file_that_is_not_a_library_is_refused_and_named_without_its_folder() {
        let folder = std::env::temp_dir().join(format!("coroq-unlocker-own-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("not-a-library.dll");
        let missing = super::load_own("rtx30", None, &folder, &file, "1.8.1");
        assert_eq!((missing.loaded, missing.reason_id), (false, "own_unread"));
        std::fs::write(&file, "not a library").unwrap();
        let refused = super::load_own("rtx30", None, &folder, &file, "1.8.1");
        assert_eq!((refused.loaded, refused.reason_id), (false, "load_failed"));
        let own = folder.file_name().unwrap().to_string_lossy().into_owned();
        assert!([&missing, &refused].iter().all(|outcome| outcome.reason.contains("not-a-library.dll") && !outcome.reason.contains(&own)));
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn a_release_is_chosen_only_where_it_is_not_the_usual_one() {
        let there = |_: &Release| true;
        let instead = |release: &Release| CARDS.map(|tier| instead_of(tier, release, there));
        assert_eq!(instead(&OLDER), CARDS.map(|tier| (tier != "rtx40").then_some(NEWER.version)));
        assert_eq!(instead(&NEWER), CARDS.map(|tier| (tier == "rtx40").then_some(OLDER.version)));
        let older_only = |release: &Release| release.version == OLDER.version;
        assert_eq!(instead_of("rtx30", &OLDER, older_only), None);
        assert_eq!(instead_of("rtx30", &NEWER, older_only), Some(OLDER.version));
    }

    #[test]
    fn its_menu_its_log_and_what_it_adds_to_a_program_stay_off() {
        for release in [&OLDER, &NEWER] {
            let text: String = release
                .quiet
                .iter()
                .map(|(section, key, value)| format!("; {key}\r\n[{section}]\r\n{key}={value}\r\n"))
                .collect();
            assert_eq!(not_quiet(&text, release.quiet), "");
            for (section, key, value) in release.quiet {
                let named = format!("[{section}] {key}={value}");
                for other in [format!("{key}=7\r\n"), format!("{key}=on\r\n"), format!("{key}=\r\n"), String::new()] {
                    let text = text.replace(&format!("{key}={value}\r\n"), &other);
                    assert_eq!(not_quiet(&text, release.quiet), named, "{other}");
                }
            }
        }
        assert_eq!((OLDER.quiet.len(), NEWER.quiet.len()), (4, 7));
    }

    #[test]
    fn the_settings_files_that_ship_are_the_ones_each_release_needs() {
        let native = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bin/native");
        for release in [&OLDER, &NEWER] {
            let text = std::fs::read_to_string(native.join(release.settings)).expect(release.settings);
            assert_eq!(not_quiet(&text, release.quiet), "", "{}", release.settings);
        }
    }

    #[test]
    fn the_settings_that_ship_cannot_be_changed_or_taken_while_they_are_held() {
        let file = std::env::temp_dir().join(format!("coroq-unlocker-held-{}.ini", std::process::id()));
        assert!(held(&file, ALONE).is_none());
        let text = "[Diagnostics]\r\nLogging=0\r\n";
        std::fs::write(&file, text).unwrap();
        for (shared, readable) in [(ALONE, false), (STILL_READ, true)] {
            let kept = held(&file, shared);
            assert!(kept.is_some());
            assert_eq!(std::fs::read(&file).is_ok(), readable);
            assert!(std::fs::write(&file, "").is_err() && std::fs::remove_file(&file).is_err());
            assert!(std::fs::rename(&file, file.with_extension("taken")).is_err());
            drop(kept);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }
        std::fs::remove_file(&file).unwrap();
    }
}

#[cfg(test)]
mod route_tests {
    use super::{Start, beside_by, native_route, preload_by, streamline_asked_by};
    use coroq_hle::mfg_unlocker::{Outcome, RouteState};
    use coroq_hle::settings::DlssFgAtStart;

    fn generating() -> Start {
        Start {
            too_late: false,
            frame_warp: false,
            xess: false,
            generation: Some(DlssFgAtStart::Asked),
            more_than_2x: false,
            missing: None,
        }
    }

    #[test]
    fn streamline_presents_on_the_cards_that_generate_without_an_unlocker() {
        for tier in ["rtx50", "rtx40"] {
            let route = native_route(tier, &generating()).unwrap();
            assert_eq!((route.state, route.native, route.tier), (RouteState::Taken, true, tier));
        }
        for tier in ["rtx30", "rtx20", "nvidia", "amd", "intel", "unknown"] {
            assert!(native_route(tier, &generating()).is_none(), "{tier}");
        }
    }

    #[test]
    fn whatever_streamline_cannot_share_keeps_the_engines_own_presenter() {
        let off = |tier, start: Start| {
            let route = native_route(tier, &start).unwrap();
            assert_eq!((route.state, route.native), (RouteState::Off, true));
            route.reason_id
        };
        assert_eq!(off("rtx50", Start { too_late: true, ..generating() }), "too_late");
        assert_eq!(off("rtx50", Start { frame_warp: true, ..generating() }), "frame_warp");
        assert_eq!(off("rtx50", Start { xess: true, ..generating() }), "xess_chosen");
        assert_eq!(off("rtx50", Start { generation: Some(DlssFgAtStart::OtherGenerator), ..generating() }), "fsr_chosen");
        assert_eq!(off("rtx50", Start { generation: Some(DlssFgAtStart::Off), ..generating() }), "fg_off_at_start");
        assert_eq!(off("rtx50", Start { generation: None, ..generating() }), "fg_off_at_start");
        assert_eq!(off("rtx50", Start { missing: Some("streamline".into()), ..generating() }), "no_interposer");
    }

    #[test]
    fn an_rtx_40_keeps_the_unlocker_for_more_than_2x() {
        let more = Start { more_than_2x: true, ..generating() };
        assert_eq!(native_route("rtx40", &more).unwrap().state, RouteState::Off);
        assert_eq!(native_route("rtx50", &more).unwrap().state, RouteState::Taken);
    }

    #[test]
    fn streamline_is_asked_for_by_name_only() {
        assert!(["1", " on ", "TRUE", "yes"].into_iter().all(|v| streamline_asked_by(Some(v))));
        assert!([None, Some(""), Some("0"), Some("off"), Some("2")].into_iter().all(|v| !streamline_asked_by(v)));
    }

    #[test]
    fn ngx_starts_beside_the_title_with_the_unlocker_on_an_rtx_40_only_and_when_asked() {
        let found = |loaded, tier| Outcome { loaded, reason_id: "loaded", reason: String::new(), tier };
        assert!(beside_by(None, false) && beside_by(Some(&found(false, "rtx50")), false));
        assert_eq!([false, true].map(|asked| beside_by(Some(&found(true, "rtx40")), asked)), [false, true]);
        for tier in ["rtx20", "rtx30", "rtx50"] {
            assert!(!beside_by(Some(&found(true, tier)), true), "{tier}");
        }
    }

    #[test]
    fn only_a_one_preloads_streamline() {
        assert!(preload_by(Some("1")));
        assert!(preload_by(Some(" 1 ")));
        for value in [None, Some(""), Some("0"), Some("on"), Some("true")] {
            assert!(!preload_by(value), "{value:?}");
        }
    }
}
