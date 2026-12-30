// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};

use crate::diag::turns::Turns;

mod ahead;
#[cfg(test)]
mod card_tests;
mod frame;
pub mod input;
mod ngx;
mod pose;
mod round;
#[cfg(test)]
mod round_card_tests;
pub(crate) mod runtime;
pub(crate) mod trace;
#[cfg(test)]
mod turning;
mod warp;
#[cfg(test)]
mod with_the_middle;

pub(crate) use frame::{
    Batch, Prepared, Ready, Shown, before_resize, held_longer, moves_images, presenter_aside, presenter_begin, presenter_fits,
    presenter_held, presenter_prepare, presenter_record, record, record_middle, rests_in_third_person, trim_disabled,
};
#[cfg(test)]
pub(crate) use frame::moves_them_for_test;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Read {
    ByTheTitle(input::Input),
    HalfWay(crate::host::middle::Hand),
}

pub fn prepare() -> String {
    let asked = if setting() { "on" } else { "off until asked (frame_warp)" };
    match frame::availability() {
        Ok(()) => match backend() {
            Backend::Ngx => match runtime::runtime() {
                Ok(r) => format!(
                    "Frame Warp (Reflex 2) can run on NGX's warp: {} {} at {}, signed by NVIDIA Corporation and pinned; {asked}",
                    runtime::FILE,
                    r.version,
                    r.path.display()
                ),
                Err((why, words)) => format!(
                    "Frame Warp (Reflex 2) can run on the engine's own warp ({} for NGX's: {words}); {asked}",
                    why.word()
                ),
            },
            Backend::Native => format!(
                "Frame Warp (Reflex 2) can run on the engine's own warp, a turn about the eye that reads no depth, with frame \
                 generation {}; {asked}",
                if with_fg() { "too" } else { "left out (COROQ_FRAME_WARP_WITH_FG=0)" }
            ),
        },
        Err((why, words)) => format!("Frame Warp (Reflex 2) cannot run ({}): {words}", why.word()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Native,
    Ngx,
}

impl Backend {
    pub fn word(self) -> &'static str {
        match self {
            Backend::Native => "native",
            Backend::Ngx => "ngx",
        }
    }
}

fn backend_of(value: Option<&str>) -> Backend {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("ngx") => Backend::Ngx,
        _ => Backend::Native,
    }
}

pub fn backend() -> Backend {
    static BACKEND: std::sync::OnceLock<Backend> = std::sync::OnceLock::new();
    *BACKEND.get_or_init(|| {
        let backend = backend_of(std::env::var("COROQ_FRAME_WARP_BACKEND").ok().as_deref());
        tracing::info!(backend = backend.word(), "frame warp: its warp (COROQ_FRAME_WARP_BACKEND=native or ngx)");
        backend
    })
}

fn switch_of(value: Option<&str>, default: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes") => true,
        Some("0" | "off" | "false" | "no") => false,
        _ => default,
    }
}

pub fn with_fg() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static TURNS: Turns = Turns::of("COROQ_FRAME_WARP_WITH_FG");
    *ON.get_or_init(|| switch_of(std::env::var("COROQ_FRAME_WARP_WITH_FG").ok().as_deref(), true)) && TURNS.on()
}

const SERIES: &str = "COROQ_FRAME_WARP_SERIES";

pub(crate) fn keeps_the_series() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static TURNS: Turns = Turns::of(SERIES);
    *ON.get_or_init(|| {
        let on = switch_of(std::env::var(SERIES).ok().as_deref(), true);
        tracing::info!(
            on,
            "frame warp: when the title gives its next image, the pictures of the one before that still wait are {} ({SERIES})",
            if on { "shown in their turn" } else { "let go, the generated ones thrown away" }
        );
        on
    }) && TURNS.on()
}

const EVEN: &str = "COROQ_FRAME_WARP_EVEN";

pub(crate) fn turns_evenly() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static TURNS: Turns = Turns::of(EVEN);
    *ON.get_or_init(|| {
        let on = switch_of(std::env::var(EVEN).ok().as_deref(), true);
        tracing::info!(
            on,
            "frame warp: a generated picture is turned {} ({EVEN})",
            if on { "from its own camera, as much as the title's" } else { "to the camera of the title's next image first" }
        );
        on
    }) && TURNS.on()
}

const SOFT_EDGES: &str = "COROQ_FRAME_WARP_SOFT_EDGES";

pub(crate) fn softens_the_edges() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static TURNS: Turns = Turns::of(SOFT_EDGES);
    *ON.get_or_init(|| {
        let on = switch_of(std::env::var(SOFT_EDGES).ok().as_deref(), true);
        tracing::info!(
            on,
            "frame warp: with mirrored edges, what a turn uncovers is {} ({SOFT_EDGES})",
            if on { "the mirrored image from its first pixel" } else { "the last column drawn out, then the mirrored image" }
        );
        on
    }) && TURNS.on()
}

pub fn parallax_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_of(std::env::var("COROQ_FRAME_WARP_PARALLAX").ok().as_deref(), false))
}

pub(crate) fn reach_radians() -> f64 {
    (f64::from(reach()) / 10.0).to_radians()
}

pub const REACHES: [u32; 6] = [10, 15, 19, 25, 30, 40];

pub const REACH_DEFAULT: u32 = 19;

static SETTING: AtomicBool = AtomicBool::new(false);
static REACH: AtomicU32 = AtomicU32::new(REACH_DEFAULT);
static EDGES: AtomicU8 = AtomicU8::new(Edges::Mirror as u8);

pub fn set_setting(on: bool) {
    if SETTING.swap(on, Relaxed) != on {
        tracing::info!(on, "frame warp: setting changed");
        if on {
            ahead::ask();
        } else {
            frame::trim_later();
        }
    }
}

pub fn setting() -> bool {
    imposed().on.unwrap_or_else(|| SETTING.load(Relaxed))
}

struct Imposed {
    on: Option<bool>,
    reach: Option<u32>,
    edges: Option<Edges>,
}

fn imposed() -> &'static Imposed {
    static IMPOSED: std::sync::OnceLock<Imposed> = std::sync::OnceLock::new();
    IMPOSED.get_or_init(|| {
        let var = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let imposed = Imposed {
            on: var("COROQ_FRAME_WARP").and_then(|v| match v.as_str() {
                "1" => Some(true),
                "0" => Some(false),
                _ => None,
            }),
            reach: var("COROQ_FRAME_WARP_REACH")
                .and_then(|v| v.parse::<u32>().ok())
                .map(nearest_reach),
            edges: var("COROQ_FRAME_WARP_EDGES").and_then(|v| Edges::of_word(&v)),
        };
        if imposed.on.is_some() || imposed.reach.is_some() || imposed.edges.is_some() {
            tracing::info!(
                on = ?imposed.on,
                reach_tenths = ?imposed.reach,
                edges = ?imposed.edges.map(Edges::word),
                "frame warp: imposed by the environment over the settings"
            );
        }
        imposed
    })
}

pub fn imposed_on() -> Option<bool> {
    imposed().on
}

fn nearest_reach(tenths: u32) -> u32 {
    REACHES
        .iter()
        .copied()
        .min_by_key(|r| r.abs_diff(tenths))
        .unwrap_or(REACH_DEFAULT)
}

pub fn set_reach(tenths: u32) {
    REACH.store(nearest_reach(tenths), Relaxed);
}

pub fn reach() -> u32 {
    imposed().reach.unwrap_or_else(|| REACH.load(Relaxed))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Edges {
    #[default]
    Mirror = 0,
    Stretch = 1,
}

impl Edges {
    pub const ALL: [Edges; 2] = [Edges::Mirror, Edges::Stretch];

    pub fn word(self) -> &'static str {
        match self {
            Edges::Mirror => "mirror",
            Edges::Stretch => "stretch",
        }
    }

    pub fn of_word(word: &str) -> Option<Edges> {
        Edges::ALL
            .into_iter()
            .find(|e| e.word().eq_ignore_ascii_case(word.trim()))
    }
}

pub fn set_edges(edges: Edges) {
    EDGES.store(edges as u8, Relaxed);
}

pub fn edges() -> Edges {
    imposed().edges.unwrap_or_else(|| {
        if EDGES.load(Relaxed) == Edges::Stretch as u8 {
            Edges::Stretch
        } else {
            Edges::Mirror
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    NoNgx,
    NoCamera,
    NoRuntime,
    Unsigned,
    UnknownBuild,
    Refused,
}

impl Unavailable {
    pub const ALL: [Unavailable; 6] = [
        Unavailable::NoNgx,
        Unavailable::NoCamera,
        Unavailable::NoRuntime,
        Unavailable::Unsigned,
        Unavailable::UnknownBuild,
        Unavailable::Refused,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Unavailable::NoNgx => "no_ngx",
            Unavailable::NoCamera => "no_camera",
            Unavailable::NoRuntime => "no_runtime",
            Unavailable::Unsigned => "unsigned",
            Unavailable::UnknownBuild => "unknown_build",
            Unavailable::Refused => "refused",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub unavailable: Option<Unavailable>,
    pub version: Option<&'static str>,
}

pub fn report() -> Report {
    match frame::availability() {
        Ok(()) => Report {
            unavailable: None,
            version: (backend() == Backend::Ngx).then(runtime::runtime).and_then(Result::ok).map(|r| r.version),
        },
        Err((why, _)) => Report {
            unavailable: Some(why),
            version: None,
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    FrameGeneration,
    Menu,
    Interface,
    Format,
    ThirdPerson,
}

impl Held {
    pub fn word(self) -> &'static str {
        match self {
            Held::FrameGeneration => "generation",
            Held::Menu => "menu",
            Held::Interface => "interface",
            Held::Format => "format",
            Held::ThirdPerson => "third_person",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Off,
    Ready,
    Warping,
    Held(Held),
    Unavailable(Unavailable),
}

impl Standing {
    pub fn word(self) -> &'static str {
        match self {
            Standing::Off => "off",
            Standing::Ready => "ready",
            Standing::Warping => "warping",
            Standing::Held(h) => h.word(),
            Standing::Unavailable(u) => u.word(),
        }
    }
}

static STANDING: AtomicU8 = AtomicU8::new(0);
static BEFORE_MENU: AtomicU8 = AtomicU8::new(0);

fn pack(s: Standing) -> u8 {
    match s {
        Standing::Off => 0,
        Standing::Ready => 1,
        Standing::Warping => 2,
        Standing::Held(h) => 16 + h as u8,
        Standing::Unavailable(u) => 32 + u as u8,
    }
}

fn stand(s: Standing) {
    let last = STANDING.swap(pack(s), Relaxed);
    if s == Standing::Held(Held::Menu) {
        BEFORE_MENU.store(before_menu(last, BEFORE_MENU.load(Relaxed)), Relaxed);
    }
}

fn before_menu(last: u8, kept: u8) -> u8 {
    if unpack(last) == Standing::Held(Held::Menu) { kept } else { last }
}

fn in_play(now: Standing, before: Standing) -> Standing {
    match (now, before) {
        (Standing::Held(Held::Menu), Standing::Off) => Standing::Ready,
        (Standing::Held(Held::Menu), before) => before,
        _ => now,
    }
}

pub fn standing_in_play() -> Standing {
    in_play(standing(), unpack(BEFORE_MENU.load(Relaxed)))
}

fn unpack(v: u8) -> Standing {
    const HELD: [Held; 5] = [
        Held::FrameGeneration,
        Held::Menu,
        Held::Interface,
        Held::Format,
        Held::ThirdPerson,
    ];
    const UNAVAILABLE: [Unavailable; 6] = [
        Unavailable::NoNgx,
        Unavailable::NoCamera,
        Unavailable::NoRuntime,
        Unavailable::Unsigned,
        Unavailable::UnknownBuild,
        Unavailable::Refused,
    ];
    match v {
        1 => Standing::Ready,
        2 => Standing::Warping,
        16..=31 => HELD
            .get(usize::from(v - 16))
            .map_or(Standing::Off, |h| Standing::Held(*h)),
        32..=47 => UNAVAILABLE
            .get(usize::from(v - 32))
            .map_or(Standing::Off, |u| Standing::Unavailable(*u)),
        _ => Standing::Off,
    }
}

pub fn standing() -> Standing {
    if !setting() {
        return Standing::Off;
    }
    match unpack(STANDING.load(Relaxed)) {
        Standing::Off => Standing::Ready,
        s => s,
    }
}

pub(crate) fn stood() -> String {
    match standing() {
        Standing::Off => "off".to_owned(),
        Standing::Held(why) => format!("on, held back ({})", why.word()),
        Standing::Unavailable(why) => format!("on, not available ({})", why.word()),
        on => format!("on, {}", on.word()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_warp_is_the_default_and_ngx_is_asked_for_by_name() {
        assert_eq!(backend_of(None), Backend::Native);
        assert_eq!(backend_of(Some("native")), Backend::Native);
        assert_eq!(backend_of(Some(" NGX ")), Backend::Ngx);
        assert_eq!(backend_of(Some("anything")), Backend::Native);
    }

    #[test]
    fn the_menu_shows_the_state_of_the_game_before_it_was_opened() {
        let menu = Standing::Held(Held::Menu);
        let hidden = Standing::Held(Held::Interface);
        assert_eq!(unpack(before_menu(pack(Standing::Warping), pack(hidden))), Standing::Warping);
        assert_eq!(unpack(before_menu(pack(menu), pack(Standing::Warping))), Standing::Warping);
        assert_eq!(in_play(menu, Standing::Warping), Standing::Warping);
        assert_eq!(in_play(menu, hidden), hidden);
        assert_eq!(in_play(menu, Standing::Off), Standing::Ready);
        assert_eq!(in_play(Standing::Off, Standing::Warping), Standing::Off);
        assert_eq!(in_play(hidden, Standing::Warping), hidden);
    }

    #[test]
    fn switches_keep_their_defaults_unless_named() {
        assert!(switch_of(None, true));
        assert!(!switch_of(Some("0"), true));
        assert!(!switch_of(Some("off"), true));
        assert!(switch_of(Some("1"), false));
        assert!(switch_of(Some("True"), false));
        assert!(!switch_of(None, false));
        assert!(switch_of(Some("maybe"), true));
    }

    #[test]
    fn standings_pack_and_unpack() {
        for s in [Standing::Off, Standing::Ready, Standing::Warping, Standing::Held(Held::Menu), Standing::Unavailable(Unavailable::Refused)] {
            let back = unpack(pack(s));
            if s == Standing::Off {
                assert_eq!(back, Standing::Off);
            } else {
                assert_eq!(back, s);
            }
        }
    }

    #[test]
    fn the_default_reach_is_one_point_nine_degrees() {
        assert_eq!(REACH_DEFAULT, 19);
        assert_eq!(nearest_reach(18), 19);
        assert_eq!(nearest_reach(100), 40);
    }
}
