// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::stamps::Stamp;
use super::{
    apart::Place,
    bindings::{self, Action, Base, Bindings, Context},
    editor, later, padmap,
    profile_text::{self, Watch},
};
pub use super::profile_text::{Profile, SECTIONS, SIMPLE_BACKGROUND, opacity_percent, panel_key_refused};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Instant, SystemTime};

#[cfg(all(test, feature = "menu-captures"))]
pub(super) static CAPTURE_PROFILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn place() -> &'static Place {
    static PLACE: std::sync::OnceLock<Place> = std::sync::OnceLock::new();
    PLACE.get_or_init(|| {
        let asked = std::env::var_os("COROQ_SETTINGS")
            .filter(|p| !p.is_empty())
            .map_or_else(|| editor::asked().with_file_name("overlay.toml"), PathBuf::from);
        Place::of(asked, "overlay.toml")
    })
}

pub fn path() -> &'static std::path::Path {
    #[cfg(all(test, feature = "menu-captures"))]
    if let Some(file) = CAPTURE_PROFILE.get() {
        return file;
    }
    &place().used
}

pub(super) fn refused_file() -> Option<&'static std::path::Path> {
    place().refused()
}

fn read() -> io::Result<String> {
    match std::fs::read_to_string(path()) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        read => read,
    }
}

fn load() -> Profile {
    let mut time = stamp();
    let text = editor::patiently(editor::EDIT_RETRIES, read).unwrap_or_else(|e| {
        tracing::warn!("settings: {} not read ({e}): the panel's and the keys' defaults until it can be", path().display());
        time = None;
        String::new()
    });
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).noted(Instant::now(), time);
    let profile = parsed(&text);
    coroq_gpu::overlay::perf::set_translator(|key| {
        use super::{lang, locale};
        let spoken = lang::current();
        match key {
            "comma" => (if spoken.comma() { "," } else { "." }).to_owned(),
            "cycle_key" => bindings::key_label(current().cycle_key),
            _ => locale::get(spoken, key).or_else(|| locale::get(lang::Lang::En, key)).unwrap_or(key).to_owned(),
        }
    });
    apply(&profile);
    profile
}

fn parsed(text: &str) -> Profile {
    let profile = profile_text::parse_with(text, |button, value, why| {
        tracing::warn!(line = format_args!("{button} = {value}"), "settings: [pad] line skipped: {why}");
    });
    match profile.base {
        Base::Action => {}
        Base::Pc => tracing::info!("settings: the keys not listed in the file are those of PC standard ([keys] layout = \"pc\")"),
        Base::Unknown => tracing::warn!(
            "settings: [keys] layout names none of the layouts of this version (\"pc\", \"action\"): the keys not listed in the file are those \
             of Action game until a layout is picked"
        ),
    }
    let moved = |map: &padmap::PadMap| -> String {
        let moved: Vec<String> = padmap::Button::ALL
            .into_iter()
            .filter(|&b| map.target(b) != b)
            .map(|b| format!("{} plays {}", b.name(), map.target(b).name()))
            .collect();
        if moved.is_empty() { "each plays its own".to_owned() } else { moved.join(", ") }
    };
    if !profile.pad.is_identity() {
        tracing::info!("settings: the controller's buttons rearranged ([pad]): {}", moved(&profile.pad));
    }
    for context in padmap::PadLayouts::CONTEXTS {
        if let Some(map) = profile.pads.get(context) {
            tracing::info!(
                on = padmap::contexts_on(),
                "settings: the controller has buttons of its own there ([pad.{}], COROQ_PAD_CONTEXTS=0: those of [pad]): {}",
                context.word(),
                moved(map)
            );
        }
    }
    profile
}

fn apply(p: &Profile) {
    let opens = p.opens_wide(coroq_gpu::overlay::bench_runs());
    coroq_gpu::overlay::perf::configure(opens, p.hidden);
    apply_options(p);
}

fn apply_options(p: &Profile) {
    coroq_gpu::overlay::perf::set_hidden(p.hidden);
    coroq_gpu::overlay::set_large_figure(p.large_rendered);
    coroq_gpu::overlay::set_corner(p.corner);
    coroq_gpu::overlay::set_simple_top_center(
        profile_text::band_enabled() && p.simple_top_center,
    );
    coroq_gpu::overlay::set_simple_rate(p.simple_fps);
    coroq_gpu::overlay::set_flow_shown(p.flow_shown);
    coroq_gpu::overlay::set_bench_place(p.bench_place);
    coroq_gpu::overlay::set_panel_scale(p.scale);
    coroq_gpu::overlay::set_background(p.opacity, p.simple_background);
    coroq_gpu::overlay::badge::set_enabled(p.shader_badge);
    coroq_gpu::overlay::advisor::set_mode(profile_text::alert_mode(p.alerts));
    coroq_gpu::overlay::set_prep_fullscreen(p.prep_fullscreen);
}

fn apply_edit(before: &Profile, after: &Profile) {
    let bench = coroq_gpu::overlay::bench_runs();
    if before.opens_wide(bench) == after.opens_wide(bench) {
        apply_options(after);
    } else {
        apply(after);
    }
}

static PROFILE: LazyLock<Mutex<Profile>> = LazyLock::new(|| Mutex::new(load()));
static SEEN: Mutex<Watch> = Mutex::new(Watch::new());

static DATE: Stamp = Stamp::of(|| std::fs::metadata(path()).and_then(|m| m.modified()).ok());

fn stamp() -> Option<SystemTime> {
    DATE.now()
}

#[cfg(test)]
pub(super) fn look_at_once() {
    LazyLock::force(&PROFILE);
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).due();
    refresh_by(stamp);
}

fn refresh() {
    refresh_by(|| DATE.last());
}

fn refresh_by(stamp: impl FnOnce() -> Option<SystemTime>) {
    let now = Instant::now();
    let Some(before) = SEEN.lock().unwrap_or_else(|e| e.into_inner()).look(now, stamp) else {
        return;
    };
    static GONE: AtomicBool = AtomicBool::new(false);
    let read = std::fs::read_to_string(path());
    let gone = matches!(&read, Err(e) if e.kind() == io::ErrorKind::NotFound);
    let met = GONE.swap(gone, Ordering::Relaxed);
    let read = if gone && (met || editor::once()) { Ok(String::new()) } else { read };
    match read {
        Ok(text) => {
            let fresh = parsed(&later::panel_over(text).0);
            let previous = {
                let mut active = PROFILE.lock().unwrap_or_else(|e| e.into_inner());
                std::mem::replace(&mut *active, fresh)
            };
            apply_edit(&previous, &fresh);
            let defaults = Bindings::of_base(fresh.base, Context::OnFoot);
            tracing::info!(
                "settings: {} changed by another program, read again: the panel's keys {} (cycling) and {} (advanced), {} actions of the stand-in pad bound otherwise than by default",
                path().display(),
                bindings::key_name(fresh.cycle_key),
                bindings::key_name(fresh.hotkey),
                Action::ALL.iter().filter(|&&a| fresh.keys.keys(a) != defaults.keys(a)).count()
            );
        }
        Err(e) => {
            SEEN.lock().unwrap_or_else(|e| e.into_inner()).unread(before);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !gone && !SAID.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    "settings: {} changed but not read ({e}): the settings in force are kept, and it is read again at the next look",
                    path().display()
                );
            }
        }
    }
}
pub static KEYS_FIXED: LazyLock<bool> =
    LazyLock::new(|| std::env::var("COROQ_KEY_BINDINGS").is_ok_and(|v| v == "0" || v.eq_ignore_ascii_case("off")));
pub static PAD_FIXED: LazyLock<bool> =
    LazyLock::new(|| std::env::var("COROQ_PAD_MAP").is_ok_and(|v| v == "0" || v.eq_ignore_ascii_case("off")));
pub fn current() -> Profile {
    LazyLock::force(&PROFILE);
    refresh();
    *PROFILE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn edit(change: impl FnOnce(&mut Profile)) -> io::Result<()> {
    let mut active = PROFILE.lock().unwrap_or_else(|e| e.into_inner());
    let path = path();
    let lock = super::write_lock::for_a_choice(path);
    let mut seen = stamp();
    let (old, waiting) = in_file(path)?;
    let (p, text) = profile_text::edit(old.as_deref(), &active, change);
    if lock.is_some() {
        editor::replace(path, &text)?;
        later::panel_written(&waiting);
        seen = stamp();
    } else {
        later::keep_panel(&old.as_deref().map_or(*active, profile_text::parse), &p);
    }
    apply_edit(&active, &p);
    *active = p;
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).noted(Instant::now(), seen);
    Ok(())
}

fn in_file(path: &std::path::Path) -> io::Result<(Option<String>, profile_text::Lines)> {
    match editor::patiently(editor::EDIT_RETRIES, || std::fs::read_to_string(path)) {
        Ok(text) => {
            let (text, waiting) = later::panel_over(text);
            Ok((Some(text), waiting))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((None, later::panel_over(String::new()).1)),
        Err(e) => Err(e),
    }
}

pub(super) fn write_waiting() -> io::Result<()> {
    let path = path();
    let before = stamp();
    let (old, waiting) = in_file(path)?;
    let text = match old {
        Some(text) => text,
        None => {
            let active = *PROFILE.lock().unwrap_or_else(|e| e.into_inner());
            profile_text::edit(None, &active, |_| {}).1
        }
    };
    editor::replace(path, &text)?;
    later::panel_written(&waiting);
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).rewritten(before, stamp());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use coroq_gpu::overlay::perf;

    #[test]
    fn an_option_changed_in_the_menu_leaves_the_view_of_the_panel_on_screen() {
        drop(PROFILE.lock());
        let own = Profile::default();
        perf::configure(true, own.hidden);
        for (option, after) in [
            ("opacity", Profile { opacity: 70, ..own }),
            ("corner", Profile { corner: 2, ..own }),
            ("scale", Profile { scale: 125, ..own }),
            ("hidden", Profile { hidden: 4, ..own }),
            ("simple_top_center", Profile { simple_top_center: true, ..own }),
            ("simple_fps", Profile { simple_fps: true, ..own }),
            ("flow_shown", Profile { flow_shown: true, ..own }),
            ("prep_fullscreen", Profile { prep_fullscreen: true, ..own }),
            ("ignore_kbm", Profile { ignore_kbm: true, ..own }),
        ] {
            apply_edit(&own, &after);
            assert!(perf::advanced(), "back to the simple view after {option}");
        }
        let wide = Profile { advanced: true, ..own };
        apply_edit(&wide, &own);
        assert!(!perf::advanced());
        apply_edit(&own, &wide);
        assert!(perf::advanced());
    }
}
