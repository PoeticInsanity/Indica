// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::D3D12_RAYTRACING_TIER_1_1;

use super::{QUERY_SUPPORT, device_tier, ensure_rt_state, queries, requested, setup_failed};

const SWITCH: &str = "COROQ_RT_GIVE_UP";

const NOTE: &str = "ray-tracing-failed.txt";

static LEFT: AtomicBool = AtomicBool::new(false);

thread_local! {
    static TRIES: Cell<bool> = const { Cell::new(false) };
}

fn wanted(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| wanted(std::env::var(SWITCH).ok().as_deref()))
}

fn folder() -> Option<&'static Path> {
    #[cfg(test)]
    if let Some(folder) = tests::FOLDER.get() {
        return Some(folder);
    }
    coroq_base::logging::title_log_dir()
}

pub(super) fn trying() -> bool {
    TRIES.get()
}

pub(super) fn left() -> bool {
    LEFT.load(Relaxed)
}

pub(crate) fn given_up() -> bool {
    left() && QUERY_SUPPORT.get() == Some(&false)
}

pub(super) fn note(failed: bool) {
    let Some(note) = folder().filter(|_| on()).map(|folder| folder.join(NOTE)) else { return };
    let done = if failed {
        std::fs::write(&note, format!("coroq {}: ray tracing could not start\n", env!("CARGO_PKG_VERSION")))
    } else {
        std::fs::remove_file(&note).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) })
    };
    if let Err(error) = done {
        tracing::warn!(%error, failed, "host ray tracing: the note that tells the next session whether it started was not kept");
    }
}

pub fn before_the_title() {
    let noted = || folder().is_some_and(|folder| folder.join(NOTE).exists());
    if !on() || !requested() || !noted() || device_tier().is_none_or(|tier| tier < D3D12_RAYTRACING_TIER_1_1.0) {
        return;
    }
    if QUERY_SUPPORT.get().is_some() || crate::raytracing::absent::walks_answered() {
        tracing::warn!(
            "host ray tracing: it could not start in the session before, but the programs of this one are chosen already: \
             it is tried at its usual moment ({SWITCH})"
        );
        return;
    }
    let since = Instant::now();
    TRIES.set(true);
    let started = ensure_rt_state().is_some();
    TRIES.set(false);
    let ms = since.elapsed().as_millis() as u64;
    if !started && setup_failed() {
        LEFT.store(true, Relaxed);
        LEFT.store(!queries(), Relaxed);
    }
    tracing::info!(
        started,
        given_up = given_up(),
        ms,
        "host ray tracing: it could not start in the session before, so it was tried before the title runs: {} ({SWITCH})",
        if started {
            "it started, and the title has it"
        } else if given_up() {
            "it did not, and the title runs as with ray tracing off"
        } else {
            "it did not, and the title was already told that it runs"
        }
    );
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::super::{RT_STATE, Standing, configure, rays_off, rays_run, reserves_blocks, standing, title_shadows_off};
    use super::*;
    use crate::raytracing::absent::{light_in_place, set_indoors_source, walks_left_out};
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

    pub(super) static FOLDER: OnceLock<PathBuf> = OnceLock::new();

    #[test]
    fn it_is_given_up_only_when_told_to() {
        assert!([Some("1"), Some(" 1 ")].into_iter().all(wanted));
        assert!(![None, Some(""), Some("0"), Some("on")].into_iter().any(wanted));
    }

    #[test]
    fn the_session_after_a_failure_runs_as_with_ray_tracing_off_or_has_it_back() {
        const CASE: &str = "COROQ_TEST_AFTER_A_FAILURE";
        const NAME: &str = "the_session_after_a_failure_runs_as_with_ray_tracing_off_or_has_it_back";
        if !is_the_child() {
            for (case, setup, give_up) in [
                ("fails for the first time", "fail", "1"),
                ("fails again", "fail", "1"),
                ("starts again", "", "1"),
                ("never failed", "", "1"),
                ("chosen already", "fail", "1"),
                ("off by the player", "fail", "1"),
                ("not told to", "fail", ""),
            ] {
                let more = [(CASE, case), ("COROQ_RT_SETUP", setup), (SWITCH, give_up), ("COROQ_RT_POSITIONS_MB", "8")];
                in_a_process_with(module_path!(), NAME, true, &more);
            }
            return;
        }
        let case = std::env::var(CASE).expect("the case");
        let here = std::env::temp_dir().join(format!("coroq-given-up-{}", std::process::id()));
        std::fs::create_dir(&here).expect("a folder of its own");
        let kept = here.join(NOTE);
        let noted = !["fails for the first time", "never failed"].contains(&case.as_str());
        if noted {
            std::fs::write(&kept, "a session before\n").expect("the note");
        }
        FOLDER.set(here.clone()).expect("the folder");
        crate::host::install_warp();
        set_indoors_source(|| 1.0);
        if case == "off by the player" {
            configure(false);
        }
        if case == "chosen already" {
            assert!(queries(), "the software card traces rays");
        }
        crate::raytracing::bvh::now_hooked(0);
        before_the_title();

        let tried = ["fails again", "starts again"].contains(&case.as_str());
        assert_eq!(RT_STATE.get().is_some(), tried, "{case}: tried ahead only after a failure");
        let off = case == "off by the player";
        let gone = case == "fails again";
        assert_eq!(given_up(), gone, "{case}");
        assert_eq!(queries(), !gone && !off, "{case}: what the programs are translated for");
        assert_eq!((rays_off(), title_shadows_off(), walks_left_out()), (gone || off, gone || off, gone || off), "{case}");
        assert_eq!(crate::raytracing::reflections::traced(), !gone && !off, "{case}");

        let made = reserves_blocks().is_some();
        assert_eq!(made, ["starts again", "never failed"].contains(&case.as_str()), "{case}");
        let stands = if off { Standing::OffBySettings } else if made { Standing::On } else { Standing::SetupFailed };
        assert_eq!((standing(), rays_run()), (stands, made), "{case}");
        let light = light_in_place();
        assert_eq!(light.is_some(), !made, "{case}: a light of our own");
        assert_eq!(light.is_some_and(|light| light.reflected_too), !made && !gone && !off, "{case}: as with ray tracing off");
        let left = match case.as_str() {
            "off by the player" | "not told to" => noted,
            _ => !made,
        };
        assert_eq!(kept.exists(), left, "{case}: what the next session is told");
        if left {
            std::fs::remove_file(&kept).expect("the note goes");
        }
        std::fs::remove_dir(&here).expect("the folder is empty");
    }
}
