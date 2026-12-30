// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use super::editor;
use coroq_game::hooks::CameraVignette;
use crate::screen_fx::{self, Fx};
use coroq_gpu::pipeline::screen_effects::Effect as Shader;
use coroq_loader::DetourError;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    Program(Shader),
    Camera(CameraVignette),
    Timecycle(Fx),
}

impl Effect {
    pub(super) const fn key(self) -> &'static str {
        match self {
            Self::Program(shader) => shader.key(),
            Self::Camera(CameraVignette::Aim) => "aim_vignette",
            Self::Camera(CameraVignette::Speed) => "speed_vignette",
            Self::Timecycle(fx) => fx.key(),
        }
    }

    pub(super) fn switch_name(self) -> &'static str {
        match self {
            Self::Program(shader) => shader.switch_name(),
            Self::Camera(CameraVignette::Aim) => "COROQ_AIM_VIGNETTE",
            Self::Camera(CameraVignette::Speed) => "COROQ_SPEED_VIGNETTE",
            Self::Timecycle(fx) => fx.switch_name(),
        }
    }

    const fn row(self) -> (&'static str, Self) {
        (self.key(), self)
    }
}

pub(super) const SCREEN_EFFECTS: [(&str, Effect); 8] = [
    Effect::Program(Shader::Vignette).row(),
    Effect::Program(Shader::DepthOfField).row(),
    Effect::Program(Shader::HeatHaze).row(),
    Effect::Program(Shader::DarkEdges).row(),
    Effect::Camera(CameraVignette::Aim).row(),
    Effect::Camera(CameraVignette::Speed).row(),
    Effect::Timecycle(Fx::FilmGrain).row(),
    Effect::Timecycle(Fx::LensFlares).row(),
];

pub fn effects_live() -> bool {
    static LIVE: OnceLock<bool> = OnceLock::new();
    *LIVE.get_or_init(|| live_of(std::env::var("COROQ_EFFECTS_LIVE").ok().as_deref()))
}

fn live_of(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Site {
    at: usize,
    rel: u8,
}

struct Guards {
    sites: [OnceLock<Site>; 2],
    refused: [AtomicBool; 2],
}

impl Guards {
    const fn new() -> Guards {
        Guards {
            sites: [const { OnceLock::new() }; 2],
            refused: [const { AtomicBool::new(false) }; 2],
        }
    }

    fn live(&self, state: CameraVignette) -> Option<Site> {
        let at = slot(state);
        let site = *self.sites[at].get()?;
        (!self.refused[at].load(Relaxed)).then_some(site)
    }

    fn switch(&self, state: CameraVignette, site: Site, off: bool) -> Result<bool, DetourError> {
        let done = unsafe { coroq_loader::set_short_jump(site.at, site.rel, off) };
        if let Err(error) = &done
            && !self.refused[slot(state)].swap(true, Relaxed)
        {
            tracing::warn!(?state, %error, "camera vignette: the guard no longer switches, the choice waits for the next start");
        }
        done
    }

    fn follow(&self, next: editor::Launch, env: impl Fn(&str) -> Option<String>) {
        for state in [CameraVignette::Aim, CameraVignette::Speed] {
            let Some(site) = self.live(state) else {
                continue;
            };
            let off = camera_off(
                state,
                next,
                env(Effect::Camera(state).switch_name()).as_deref(),
            );
            if let Ok(true) = self.switch(state, site, off) {
                tracing::info!(
                    ?state,
                    off,
                    "camera vignette and metering shift switched while the title runs"
                );
            }
        }
    }
}

static GUARDS: Guards = Guards::new();

const fn slot(state: CameraVignette) -> usize {
    match state {
        CameraVignette::Aim => 0,
        CameraVignette::Speed => 1,
    }
}

pub unsafe fn arm_camera_vignette(
    state: CameraVignette,
    at: usize,
    rel: u8,
) -> Result<bool, DetourError> {
    let off = camera_vignette_off(state);
    unsafe { coroq_loader::set_short_jump(at, rel, off) }?;
    let _ = GUARDS.sites[slot(state)].set(Site { at, rel });
    Ok(off)
}

pub(super) fn follow(next: editor::Launch) {
    GUARDS.follow(next, |name| std::env::var(name).ok());
    for (&(_, effect), off) in SCREEN_EFFECTS.iter().zip(next.effects_off) {
        match effect {
            Effect::Program(shader) => coroq_gpu::pipeline::screen_effects::follow(shader, !off),
            Effect::Timecycle(fx) => screen_fx::set(fx, timecycle_off(off, std::env::var(fx.switch_name()).ok().as_deref())),
            Effect::Camera(_) => {}
        }
    }
}

pub(super) fn timecycle_off(file_off: bool, value: Option<&str>) -> bool {
    match value.map(str::trim) {
        Some("0") => true,
        Some("1") => false,
        _ => file_off,
    }
}

#[cfg(test)]
thread_local! {
    static TEST_LIVE: std::cell::Cell<Option<[bool; 2]>> = const { std::cell::Cell::new(None) };
    static TEST_PROGRAMS_LIVE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) fn as_with_the_title() {
    TEST_LIVE.set(Some([true; 2]));
    TEST_PROGRAMS_LIVE.set(Some(true));
}

pub(super) fn live_row(at: usize) -> bool {
    match SCREEN_EFFECTS.get(at) {
        Some((_, Effect::Camera(state))) => {
            #[cfg(test)]
            if let Some(rows) = TEST_LIVE.get() {
                return rows[slot(*state)];
            }
            GUARDS.live(*state).is_some()
        }
        Some((_, Effect::Program(_))) => {
            #[cfg(test)]
            if let Some(on) = TEST_PROGRAMS_LIVE.get() {
                return on;
            }
            coroq_gpu::pipeline::screen_effects::live()
        }
        Some((_, Effect::Timecycle(_))) => true,
        None => false,
    }
}

pub fn camera_vignette_off(state: CameraVignette) -> bool {
    let name = Effect::Camera(state).switch_name();
    camera_off(
        state,
        editor::startup(),
        std::env::var(name).ok().as_deref(),
    )
}

fn camera_off(state: CameraVignette, launch: editor::Launch, value: Option<&str>) -> bool {
    match value.map(str::trim) {
        Some("0") => true,
        Some("1") => false,
        _ => SCREEN_EFFECTS
            .iter()
            .zip(launch.effects_off)
            .any(|((_, e), off)| *e == Effect::Camera(state) && off),
    }
}

pub(super) fn motion_blur_value(text: &str) -> Option<f64> {
    match text.trim() {
        "0" => Some(0.0),
        "1" => Some(1.0),
        _ => None,
    }
}

const BLUR_SCALE_KEY: &str = "motion_blur_scale";
static BLUR_DIVISOR_PUT: AtomicU32 = AtomicU32::new(0);
static BLUR_PUT_BITS: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, Debug, PartialEq)]
enum BlurCut {
    None,
    ByAsked,
    ByGiven,
}

fn blur_cut_by(value: Option<&str>) -> BlurCut {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => BlurCut::None,
        Some("asked") => BlurCut::ByAsked,
        _ => BlurCut::ByGiven,
    }
}

fn blur_cut() -> BlurCut {
    static CUT: OnceLock<BlurCut> = OnceLock::new();
    *CUT.get_or_init(|| {
        let cut = blur_cut_by(std::env::var("COROQ_FG_MOTION_BLUR").ok().as_deref());
        tracing::info!(
            "settings: motion blur under frame generation {} (COROQ_FG_MOTION_BLUR: 0 keeps it as it is, asked counts \
             the pictures asked for)",
            match cut {
                BlurCut::None => "kept as it is",
                BlurCut::ByAsked => "divided by the pictures asked for each of the title's frames",
                BlurCut::ByGiven => "divided by the pictures shown for each of the title's frames",
            }
        );
        cut
    })
}

fn blur_divisor() -> u32 {
    use coroq_gpu::presentation::framegen::dlssfg;
    1 + match blur_cut() {
        BlurCut::None => 0,
        BlurCut::ByAsked => dlssfg::asked_each(),
        BlurCut::ByGiven => dlssfg::given_each(),
    }
}

fn scaled_blur(base: f64, divisor: u32) -> f64 {
    base / f64::from(divisor.max(1))
}

pub(super) fn blur_due() -> bool {
    let put = BLUR_DIVISOR_PUT.load(Relaxed);
    put != 0 && put != blur_divisor()
}

pub(super) fn blur_is_ours(key: &str, title_known: bool, was: f64) -> bool {
    let bits = BLUR_PUT_BITS.load(Relaxed);
    key == BLUR_SCALE_KEY && title_known && bits != 0 && (was as f32).to_bits() == bits
}

pub(super) unsafe fn put_blur(block: *mut u8, opts: &[super::Opt]) -> Option<u32> {
    let divisor = blur_divisor();
    BLUR_DIVISOR_PUT.store(divisor, Relaxed);
    if divisor == 1 && BLUR_PUT_BITS.load(Relaxed) == 0 {
        return None;
    }
    let o = opts.iter().find(|o| o.def.key == BLUR_SCALE_KEY)?;
    let base = o.written().or(o.title)?;
    let v = scaled_blur(base, divisor);
    unsafe { super::put(block, o.def.target, v) };
    BLUR_PUT_BITS.store(if divisor == 1 { 0 } else { (v as f32).to_bits() }, Relaxed);
    Some(divisor)
}

#[cfg(test)]
mod blur_tests {
    use super::*;
    use coroq_game::settings::{Kind, PLAYER_OPTIONS, TakesEffect, Target};

    #[test]
    fn motion_blur_is_one_shown_picture_long_under_frame_generation() {
        assert_eq!(scaled_blur(1.0, 1), 1.0);
        assert_eq!(scaled_blur(1.0, 2), 0.5);
        assert_eq!(scaled_blur(1.5, 4), 0.375);
        assert_eq!(scaled_blur(1.0, 0), 1.0);
        let def = PLAYER_OPTIONS.iter().find(|s| s.key == BLUR_SCALE_KEY).unwrap();
        assert!(matches!(def.target, Target::Field { kind: Kind::F32, .. }));
        assert_eq!(def.when, TakesEffect::Now);
    }

    #[test]
    fn motion_blur_follows_the_pictures_shown_unless_told() {
        for value in ["0", "off", " OFF ", "false", "No"] {
            assert_eq!(blur_cut_by(Some(value)), BlurCut::None, "{value:?}");
        }
        for value in ["asked", " Asked "] {
            assert_eq!(blur_cut_by(Some(value)), BlurCut::ByAsked, "{value:?}");
        }
        for value in [None, Some("1"), Some("on"), Some("")] {
            assert_eq!(blur_cut_by(value), BlurCut::ByGiven, "{value:?}");
        }
    }

    #[test]
    fn only_the_scaled_value_put_is_taken_for_ours() {
        assert!(!blur_is_ours(BLUR_SCALE_KEY, true, 0.5));
        BLUR_PUT_BITS.store(0.5f32.to_bits(), Relaxed);
        assert!(blur_is_ours(BLUR_SCALE_KEY, true, 0.5));
        assert!(!blur_is_ours(BLUR_SCALE_KEY, false, 0.5));
        assert!(!blur_is_ours(BLUR_SCALE_KEY, true, 1.0));
        assert!(!blur_is_ours("motion_blur_limit", true, 0.5));
        BLUR_PUT_BITS.store(0, Relaxed);
    }
}
