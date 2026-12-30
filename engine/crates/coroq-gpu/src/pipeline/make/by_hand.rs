// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use coroq_shader::emit::{RrRtBlend, RrStrip};

use super::super::host::{HostPipeline, Named};
use super::super::shader_code::Slot;
use super::super::{Shader, Translated, generation, rr_strip, shader_replace, translate};
use super::{Pending, pressure};
use crate::diag::turns::{self, Turns};
use crate::host::vendor_profile::{self, AMD, INTEL, NVIDIA};
use crate::presentation::upscale::rr::beer::{self, Part};
use crate::presentation::upscale::rr::denoising;
use crate::raytracing::reflections::{
    PANES_SWITCH, full_resolution, panes_filtered, panes_have_every_ray, panes_keep_the_titles_filter, panes_program_made,
};
use crate::raytracing::rested::{self, Chain};
use crate::submission::draw::{keeps_translation, launch_runs};
use Runs::{Asked, Never, Unasked};
use lists::Lists;

mod light_hold;
mod lists;
mod rayless;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(in crate::pipeline) use tests::{a_run_of, a_run_of_ours, made_at_rest};

const SWITCH: &str = "COROQ_BY_HAND";

const RADEON: &str = "COROQ_BY_HAND_RADEON";

const TIMED_ON_A_RYZEN: [&str; 13] = [
    "cf7a9d328289d2a8",
    "577248728544d74b",
    "3811b0734e389cd6",
    "117143a278e9a631",
    "0e366d15868e17bd",
    "fd46520032208bed",
    "e535cfd7baac93b8",
    "3d002bca51069e01",
    "f753697c1c03772b",
    "5964b734c70b91eb",
    "7842e2ce8ccd9280",
    "5e3dd99e0f067aee",
    "bc6ca78d5425c179",
];

static TURNS: Turns = Turns::of(SWITCH);

static SUN: Lot = Lot::of("COROQ_BY_HAND_SUN", true);

static LEAVES: Lot = Lot::of("COROQ_BY_HAND_LEAVES", true);

static SORTS: Lot = Lot::of("COROQ_BY_HAND_SORTS", true);

static RAYS: Lot = Lot::of("COROQ_BY_HAND_RAYS", true);

static BINS: Lot = Lot::of("COROQ_BY_HAND_BINS", true);

static TAA: Lot = Lot::of("COROQ_BY_HAND_TAA", true);

static GROUPS: Lot = Lot::of("COROQ_BY_HAND_GROUPS", false);

static FOG: Lot = Lot::of("COROQ_BY_HAND_FOG", true);

static PROBES: Lot = Lot::of("COROQ_BY_HAND_PROBES", false);

static SMALL: Lot = Lot::of("COROQ_BY_HAND_SMALL", true);

static SCREEN: Lot = Lot::of("COROQ_BY_HAND_SCREEN", false);

static CLOUDS: Lot = Lot::of("COROQ_BY_HAND_CLOUDS", false);

static BLUR: Lot = Lot::of("COROQ_BY_HAND_BLUR", true);

static VOLUME: Lot = Lot::on("COROQ_BY_HAND_VOLUME", &[NVIDIA, AMD]);

static EDGES: Lot = Lot::of("COROQ_BY_HAND_EDGES", false);

static EMITTERS: Lot = Lot::of("COROQ_BY_HAND_EMITTERS", true);

static THROWN: Lot = Lot::of("COROQ_BY_HAND_THROWN", true);

static THROWN_FROM_EDGES: Lot = Lot::of("COROQ_BY_HAND_THROWN_EDGES", false);

static SMOKE: Lot = Lot::of("COROQ_BY_HAND_SMOKE", true);

static LAMPS_IN_SMOKE: Lot = Lot::of("COROQ_BY_HAND_LAMPS", true);

static BLOCKS: Lot = Lot::of("COROQ_BY_HAND_BLOCKS", false);

static SHADOWS: Lot = Lot::of("COROQ_BY_HAND_SHADOWS", true);

static LIGHT: Lot = Lot::of("COROQ_BY_HAND_LIGHT", true);

static LOTS: [&Lot; 23] = [
    &SUN, &LEAVES, &SORTS, &RAYS, &BINS, &TAA, &GROUPS, &FOG, &PROBES, &SCREEN, &CLOUDS, &SMALL, &BLUR, &VOLUME, &EDGES,
    &EMITTERS, &THROWN, &THROWN_FROM_EDGES, &SMOKE, &LAMPS_IN_SMOKE, &BLOCKS, &SHADOWS, &LIGHT,
];

static RAY_PACKETS: Lot = Lot::of("COROQ_RAY_PACKETS_WIDE", true);

static PANES: Lot = Lot::of(PANES_SWITCH, true);

static RAW: Lot = Lot::of("COROQ_BY_HAND_RAW", true);

static SPREAD_RAYS: Lot = Lot::of("COROQ_RR_SPREAD_RAYS", true);

static SHARED_LOOKS: Lot = Lot::of("COROQ_GI_FILL_SHARED", true);

static LAUNCH_RUNS: Lot = Lot::of("COROQ_LAUNCH_RUNS", false);

const SUN_SHADOWS: [&str; 4] = ["191ecaed66eea3b1", "ab5455fc6abb804f", "65de113e23fa4fdd", "804b342cb4b9d1e9"];

struct Lot {
    switch: &'static str,
    unasked: bool,
    unasked_on: &'static [u32],
    turns: Turns,
    wanted: OnceLock<bool>,
}

impl Lot {
    const fn of(switch: &'static str, unasked: bool) -> Lot {
        Lot { switch, unasked, unasked_on: &[], turns: Turns::of(switch), wanted: OnceLock::new() }
    }

    const fn on(switch: &'static str, unasked_on: &'static [u32]) -> Lot {
        Lot { switch, unasked: false, unasked_on, turns: Turns::of(switch), wanted: OnceLock::new() }
    }

    fn unasked_by(&self, vendor: u32) -> bool {
        self.unasked || self.unasked_on.contains(&vendor)
    }

    fn wanted(&self) -> bool {
        *self.wanted.get_or_init(|| match std::env::var(self.switch) {
            Ok(value) => value.trim() != "0",
            Err(_) => self.unasked_by(vendor_profile::vendor()) || self.turns.takes_turns(),
        })
    }

    fn named(&self) -> bool {
        let asked = || std::env::var(self.switch).is_ok_and(|value| value.trim() != "0");
        self.switch.starts_with(SWITCH) && (self.turns.takes_turns() || asked())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Runs {
    Never,
    Asked,
    Unasked,
}

struct Program {
    hash: &'static str,
    code: &'static [u8],
    cuts: &'static [Cut],
    lists: [&'static str; 4],
    lot: Option<&'static Lot>,
    radeon: Runs,
    arc: Runs,
}

impl Program {
    fn on(&self, vendor: u32) -> Runs {
        match vendor {
            NVIDIA => Unasked,
            AMD if self.radeon == Unasked && waits_on_a_radeon(self.hash) => Asked,
            AMD => self.radeon,
            INTEL => self.arc,
            _ => Asked,
        }
    }
}

fn waits_on_a_radeon(hash: &str) -> bool {
    static WAIT: OnceLock<bool> = OnceLock::new();
    let asked = || std::env::var(RADEON).is_ok_and(|value| value.trim() == "0");
    TIMED_ON_A_RYZEN.contains(&hash) && *WAIT.get_or_init(asked)
}

const FILL: &str = "COROQ_GI_DISOCCLUSION_FILL";

struct Cut {
    switch: &'static str,
    code: &'static [u8],
    unasked_on: &'static [u32],
}

impl Cut {
    fn switches(&self) -> impl Iterator<Item = &'static str> {
        self.switch.split('+')
    }

    fn made(&self, value: impl Fn(&str) -> Option<String>, vendor: u32) -> bool {
        self.switches().all(|switch| match value(switch).as_deref().map(str::trim) {
            Some("0") => true,
            Some("1") => false,
            _ => self.unasked_on.contains(&vendor),
        })
    }
}

impl Program {
    fn cut_by(&self, value: impl Fn(&str) -> Option<String>, vendor: u32) -> Option<&'static Cut> {
        self.cuts.iter().find(|cut| cut.made(&value, vendor))
    }

    fn cut(&self) -> Option<&'static Cut> {
        self.cut_by(|switch| std::env::var(switch).ok(), vendor_profile::vendor())
    }

    fn fills(&self) -> bool {
        self.cut().is_none_or(|cut| cut.switches().all(|switch| switch != FILL))
    }

    fn code(&self) -> &'static [u8] {
        self.cut().map_or(self.code, |cut| cut.code)
    }

    fn digest(&self) -> [u8; 32] {
        digest(self.code(), self.lists)
    }

    fn forms(&'static self, vendor: u32) -> impl Iterator<Item = Form> {
        let (program, lists) = (self.hash, self.lists);
        let by_itself = self.cut_by(|_| None, vendor);
        let runs = move |cut: &Cut| by_itself.is_some_and(|one| std::ptr::eq(one, cut));
        let cuts = self.cuts.iter().map(move |cut| (Some(cut.switch), runs(cut), cut.code));
        [(None, false, self.code)].into_iter().chain(cuts).map(move |(without, unasked, code)| Form {
            program,
            without,
            unasked,
            digest: digest(code, lists),
            code,
            lists,
        })
    }
}

fn digest(code: &[u8], lists: [&str; 4]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    for part in [code].into_iter().chain(lists.map(str::as_bytes)) {
        h.update(&(part.len() as u64).to_le_bytes()).update(part);
    }
    *h.finalize().as_bytes()
}

#[derive(Debug, Clone, Copy)]
pub struct Form {
    pub program: &'static str,
    pub without: Option<&'static str>,
    pub unasked: bool,
    pub digest: [u8; 32],
    pub code: &'static [u8],
    pub lists: [&'static str; 4],
}

macro_rules! program {
    ($hash:literal) => {
        program!($hash, None)
    };
    ($hash:literal, $lot:expr) => {
        program!($hash, $lot, radeon: Asked, arc: Asked)
    };
    ($hash:literal, $lot:expr, form: $form:literal) => {
        program!($hash, $lot, form: $form, radeon: Asked, arc: Asked, without: [])
    };
    ($hash:literal, $lot:expr, radeon: $radeon:expr, arc: $arc:expr) => {
        program!($hash, $lot, radeon: $radeon, arc: $arc, without: [])
    };
    ($hash:literal, $lot:expr, radeon: $radeon:expr, arc: $arc:expr, without: [$($without:tt)*]) => {
        program!($hash, $lot, form: "compute", radeon: $radeon, arc: $arc, without: [$($without)*])
    };
    (
        $hash:literal, $lot:expr, form: $form:literal, radeon: $radeon:expr, arc: $arc:expr,
        without: [$($switch:literal, unasked on $makers:expr);*]
    ) => {
        Program {
            hash: $hash,
            code: include_bytes!(concat!("../../../../../shaders/by-hand/", $hash, ".", $form, ".dxil")),
            cuts: &[$(Cut {
                switch: $switch,
                code: include_bytes!(concat!("../../../../../shaders/by-hand/cut/", $switch, "/", $hash, ".compute.dxil")),
                unasked_on: &$makers,
            }),*],
            lists: [
                include_str!(concat!("../../../../../shaders/by-hand/", $hash, ".compute.cbvs")),
                include_str!(concat!("../../../../../shaders/by-hand/", $hash, ".compute.srvs")),
                include_str!(concat!("../../../../../shaders/by-hand/", $hash, ".compute.tsrvs")),
                include_str!(concat!("../../../../../shaders/by-hand/", $hash, ".compute.tuavs")),
            ],
            lot: $lot,
            radeon: $radeon,
            arc: $arc,
        }
    };
}

const LINE_EVERY: Duration = Duration::from_secs(5);

static PACKETS_BY: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

static PROGRAMS: [Program; 47] = [
    program!("2dc364df5d3278b8"),
    program!(
        "940c2635dc1312f4", None, radeon: Unasked, arc: Asked, without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!(
        "34fb51b8a0312e82", Some(&LIGHT), radeon: Unasked, arc: Asked, without: [
            "COROQ_GI_DISOCCLUSION_FILL+COROQ_BY_HAND_PRECISE", unasked on [AMD];
            "COROQ_GI_DISOCCLUSION_FILL", unasked on [AMD];
            "COROQ_BY_HAND_PRECISE", unasked on [AMD]
        ]
    ),
    program!(
        "f0c91b4d2578f5bf", None, radeon: Unasked, arc: Asked, without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!(
        "8cb27ccf2d50c606", None, radeon: Unasked, arc: Asked, without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!(
        "cf7a9d328289d2a8", None, radeon: Unasked, arc: Asked, without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!("71883e40620a567a"),
    program!(
        "191ecaed66eea3b1", Some(&SUN), radeon: Unasked, arc: Asked,
        without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!("ab5455fc6abb804f", Some(&LEAVES)),
    program!("3b471c122be79b3e", Some(&SORTS)),
    program!("4fb416369fc50b6e", Some(&SORTS)),
    program!("764ca63daec9c616", Some(&SORTS)),
    program!("2809db6c31de483d", Some(&RAYS), radeon: Asked, arc: Never),
    program!("9d1d228b02e56a96", Some(&RAYS)),
    program!("b1317a69b11072be", Some(&BINS), radeon: Never, arc: Never),
    program!("e622b718b6d9b057", Some(&BINS)),
    program!("488b12f581b37bfc", Some(&TAA)),
    program!("17af15c4015cb4b6", Some(&GROUPS), radeon: Never, arc: Asked),
    program!("55679a0547649d0b", Some(&GROUPS), radeon: Never, arc: Asked),
    program!(
        "577248728544d74b", Some(&FOG), radeon: Unasked, arc: Asked,
        without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!("2fe078146e7045ff", Some(&PROBES)),
    program!("ba8d7e9186d13c60", Some(&PROBES)),
    program!("5a51983c7d66607b", Some(&PROBES)),
    program!("a53a7977fe762268", Some(&PROBES)),
    program!(
        "3811b0734e389cd6", Some(&SMALL), radeon: Unasked, arc: Asked,
        without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!("51b2cf55e244b3f5", Some(&SMALL)),
    program!("cb6adcc6da2613ff", Some(&SMALL)),
    program!(
        "117143a278e9a631", Some(&SCREEN), radeon: Unasked, arc: Asked,
        without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!("731a39171b568298", Some(&SCREEN)),
    program!("0e366d15868e17bd", Some(&SCREEN), radeon: Unasked, arc: Asked),
    program!(
        "fd46520032208bed", Some(&SCREEN), radeon: Unasked, arc: Asked,
        without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!("982f3cccd5c04294", Some(&CLOUDS)),
    program!("e535cfd7baac93b8", Some(&SCREEN), radeon: Unasked, arc: Asked),
    program!("3d002bca51069e01", Some(&BLUR), radeon: Unasked, arc: Asked),
    program!("f753697c1c03772b", Some(&BLUR), radeon: Unasked, arc: Asked),
    program!(
        "5964b734c70b91eb", Some(&VOLUME), radeon: Unasked, arc: Asked,
        without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!("df11dcd012cd7382", Some(&EDGES)),
    program!(
        "7842e2ce8ccd9280", Some(&EMITTERS), radeon: Unasked, arc: Asked,
        without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!(
        "5e3dd99e0f067aee", Some(&EMITTERS), radeon: Unasked, arc: Asked,
        without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!("ae0deeafe219c15c", Some(&THROWN)),
    program!("57f1b81de55c2842", Some(&THROWN_FROM_EDGES)),
    program!(
        "bc6ca78d5425c179", Some(&SMOKE), radeon: Unasked, arc: Asked,
        without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!(
        "6697dff15287e544", Some(&LAMPS_IN_SMOKE), radeon: Asked, arc: Asked,
        without: ["COROQ_BY_HAND_PRECISE", unasked on [AMD]]
    ),
    program!("339d476c267c03c7", Some(&BLOCKS)),
    program!("5cf00dc39042edaf", Some(&SHADOWS)),
    program!("65de113e23fa4fdd", Some(&SHADOWS)),
    program!("804b342cb4b9d1e9", Some(&SHADOWS)),
];

static WIDE_PACKETS: [Program; 2] = [
    program!("9d1d228b02e56a96", Some(&RAY_PACKETS), form: "wide"),
    program!("2809db6c31de483d", Some(&RAY_PACKETS), form: "wide", radeon: Asked, arc: Never, without: []),
];

static PANES_FILTER: Program = program!(
    "34992f2b65a789a5", Some(&PANES), radeon: Asked, arc: Asked, without: ["COROQ_RR_PANES_LEFTOVERS", unasked on []]
);

static RAW_REFLECTIONS: Program = program!("71883e40620a567a", Some(&RAW), form: "raw");

static EVERY_RAY: Program = program!("71883e40620a567a", Some(&RAW), form: "every-ray");

static EVERY_RAY_MADE: OnceLock<HostPipeline> = OnceLock::new();

static LONGER_NOISE: Program = program!("f0c91b4d2578f5bf", None, form: "longer");

static LONGER_NOISE_MADE: OnceLock<HostPipeline> = OnceLock::new();

static LIGHT_HOLD: Program = program!("34fb51b8a0312e82", None, form: "hold");

static LOOKS_SHARED: Program =
    program!("34fb51b8a0312e82", None, form: "looks-shared", radeon: Unasked, arc: Asked, without: []);

static LOOKS_SHARED_MADE: OnceLock<HostPipeline> = OnceLock::new();

static LOOKS_SHARED_AT_REST: Program = program!("34fb51b8a0312e82", None, form: "rested-looks-shared");

static LOOKS_SHARED_AT_REST_MADE: OnceLock<HostPipeline> = OnceLock::new();

static OF_A_RUN: [Program; 4] = [
    program!("7842e2ce8ccd9280", None, form: "run"),
    program!("5e3dd99e0f067aee", None, form: "run"),
    program!("57f1b81de55c2842", None, form: "run"),
    program!("ae0deeafe219c15c", None, form: "run"),
];

static OF_A_RUN_MADE: [OnceLock<HostPipeline>; OF_A_RUN.len()] = [const { OnceLock::new() }; OF_A_RUN.len()];

static NOTHING_HIT: Program = program!("6d7fe7745ab9c6d8", Some(&rayless::LOT));

static NO_RAY: Program = program!("6d7fe7745ab9c6d8", None, form: "room");

pub(in crate::pipeline) struct AtRest {
    program: Program,
    chain: &'static Chain,
    made: OnceLock<HostPipeline>,
}

impl AtRest {
    const fn of(program: Program, chain: &'static Chain) -> AtRest {
        AtRest { program, chain, made: OnceLock::new() }
    }

    pub(in crate::pipeline) fn made(&self) -> Option<&HostPipeline> {
        self.made.get()
    }
}

pub(in crate::pipeline) static LIGHT_AT_REST: AtRest =
    AtRest::of(program!("34fb51b8a0312e82", None, form: "rested"), &rested::LIGHT);
pub(in crate::pipeline) static MIRRORS_AT_REST: AtRest =
    AtRest::of(program!("71883e40620a567a", None, form: "rested"), &rested::MIRRORS);

pub(in crate::pipeline) fn light_at_rest() -> Option<&'static HostPipeline> {
    let shared = LOOKS_SHARED_AT_REST_MADE.get().filter(|_| SHARED_LOOKS.turns.on());
    shared.or_else(|| LIGHT_AT_REST.made())
}

static AT_REST: [&AtRest; 2] = [&LIGHT_AT_REST, &MIRRORS_AT_REST];

fn every_program() -> impl Iterator<Item = &'static Program> {
    static EACH: OnceLock<Vec<&Program>> = OnceLock::new();
    EACH.get_or_init(|| PROGRAMS.iter().map(in_the_form_asked_for).chain([&PANES_FILTER]).collect()).iter().copied()
}

fn in_the_form_asked_for(program: &'static Program) -> &'static Program {
    if !RAY_PACKETS.wanted() || !RAYS.wanted() || RAYS.turns.takes_turns() {
        return program;
    }
    WIDE_PACKETS.iter().find(|wide| wide.hash == program.hash).unwrap_or(program)
}

fn named(program: &Program) -> bool {
    program.lot.is_some_and(Lot::named)
}

fn chosen(
    program: &Program,
    (value, named): (Option<&str>, bool),
    vendor: u32,
    mesh_shaders: bool,
    lost: bool,
) -> bool {
    match value.map(str::trim) {
        Some("0") => false,
        Some("all") => true,
        Some(_) => program.on(vendor) != Never,
        None => (program.on(vendor) == Unasked || named && program.on(vendor) == Asked) && mesh_shaders && !lost,
    }
}

fn may_rest(value: Option<&str>, lost: bool) -> bool {
    !lost || value.is_some_and(|value| value.trim() != "0")
}

fn bindings_are_named() -> bool {
    coroq_shader::emit::global_promote_bindings_enabled() || std::env::var_os("COROQ_PROMOTE_BINDINGS").is_none()
}

static HERE: OnceLock<Vec<&'static str>> = OnceLock::new();

pub(in crate::pipeline) fn in_use() -> Vec<&'static str> {
    HERE.get().into_iter().flatten().copied().chain(rayless::in_use()).collect()
}

fn here() -> &'static [&'static str] {
    HERE.get_or_init(|| {
        let mesh_shaders = crate::host::host().is_some_and(|host| host.mesh_shaders());
        let lost = crate::host::our_shaders_rest();
        let (asked, vendor) = (std::env::var(SWITCH).ok(), vendor_profile::vendor());
        let bound = bindings_are_named();
        let taken = |program: &Program, lost: bool| {
            bound && asked_for(program) && chosen(program, (asked.as_deref(), named(program)), vendor, mesh_shaders, lost)
        };
        let here: Vec<_> = every_program().filter(|program| taken(program, lost)).map(|program| program.hash).collect();
        if lost && every_program().any(|program| taken(program, false) && !taken(program, true)) {
            crate::host::our_shaders_gave_way();
        }
        let on = !here.is_empty();
        tracing::info!(
            on,
            lost,
            programs = here.len(),
            "pipelines: {} ({SWITCH}: when not set, on a GeForce RTX or GTX 16, and on a Radeon RX 6000 or later those timed \
             faster there, but not in the session after a card lost while they ran; 1 on every \
             card, but for the few that cost a Radeon or an Arc more than the title's, all for those too, 0 on none; one of \
             the {SWITCH}_ switches at 1 brings its own to a Radeon or an Arc without the others; \
             {RADEON}=0 makes the thirteen that only the graphics part of a Ryzen has timed wait to be asked for on a Radeon; \
             {}=0 leaves the sun's shadows to the title's, {}=0 those \
             through leaves, {}=0 the sorts of the pieces of objects ({}=1 brings ours for whole objects), {}=0 the lists of rays, \
             {}=0 the exposure and the jobs of the light probes, {}=0 the pixels new to the image, {}=0 the fog laid over it, {}=1 \
             brings ours for the light of what the rays of the light probes hit, {}=0 leaves the title's for the reflections \
             without its denoisers under Ray Reconstruction, {}=1 brings ours for the openings, the heat, the water, the \
             grid of light levels and the past of the picture, {}=1 ours for the clouds, {}=0 leaves the title's for the \
             sparks, the smoke and the flames that objects give off, {}=0 the march through the smoke and the mist where \
             there is no cloud; {}=0 lists the rays with 64 lanes instead of 1,024; \
             {}=1 or 0: ours or the title's \
             blur what shows through transparent surfaces; {}=1 or 0: ours or the title's make small steps of the light \
             around; {}=1 or 0: ours or the title's smooths the light held in depth; {}=1: ours ends the image's \
             own anti-aliasing; {}=1 or 0: ours or the title's make the sparks, the smoke and the flames that objects \
             throw; {}=1: ours makes those thrown from the edges of triangles; {}=1 or 0: ours or the title's light \
             the smoke and the mist \
             with the lamps; {}=1: ours moves the triangles of what breaks to where there is room; {}=1 or 0: ours or \
             the title's find the shadows of the lamps, and those of the sun that need no map; {}=1 or 0: ours, in all its \
             forms, or the title's settles the light the rays bring)",
            if on { "programs of our own run in place of some of the title's" } else { "the title's own programs run" },
            SUN.switch,
            LEAVES.switch,
            SORTS.switch,
            GROUPS.switch,
            RAYS.switch,
            BINS.switch,
            TAA.switch,
            FOG.switch,
            PROBES.switch,
            RAW.switch,
            SCREEN.switch,
            CLOUDS.switch,
            EMITTERS.switch,
            SMOKE.switch,
            RAY_PACKETS.switch,
            BLUR.switch,
            SMALL.switch,
            VOLUME.switch,
            EDGES.switch,
            THROWN.switch,
            THROWN_FROM_EDGES.switch,
            LAMPS_IN_SMOKE.switch,
            BLOCKS.switch,
            SHADOWS.switch,
            LIGHT.switch
        );
        here
    })
}

fn of(shader: &Shader) -> Option<&'static Program> {
    let plain = shader.stage == "compute" && shader.prune.is_none() && shader.fp16 == 0 && !shader.fixed_rows;
    every_program().chain([&NOTHING_HIT]).find(|program| plain && program.hash == shader.hash)
}

fn reads_what_is_written(program: &Program) -> bool {
    !SUN_SHADOWS.contains(&program.hash) || shader_replace::wide_tiles()
}

fn taken(program: &Program) -> bool {
    here().contains(&program.hash)
        && program.lot.is_none_or(Lot::wanted)
        && reads_what_is_written(program)
        && !keeps_translation(program.hash)
}

pub(in crate::pipeline) fn taken_here() -> impl Iterator<Item = (&'static str, [u8; 32])> {
    every_program().filter(|program| taken(program)).map(|program| (program.hash, program.digest()))
}

pub(in crate::pipeline) fn of_the_cards_of(vendor: u32) -> impl Iterator<Item = Form> {
    let unasked = move |program: &&Program| program.lot.is_none_or(|lot| lot.unasked_by(vendor));
    let each = PROGRAMS.iter().map(in_the_form_asked_for).filter(unasked);
    let chosen = move |program: &&Program| chosen(program, (None, false), vendor, true, false);
    each.filter(chosen).flat_map(move |program| program.forms(vendor))
}

fn asked() -> bool {
    std::env::var(SWITCH).is_ok_and(|value| value.trim() != "0")
}

fn asked_for(program: &Program) -> bool {
    program.hash != PANES_FILTER.hash || rr_strip::blend() != RrRtBlend::Off
}

fn for_ray_reconstruction(title: &Shader) -> Option<&'static Program> {
    let form = if SPREAD_RAYS.wanted() { &RAW_REFLECTIONS } else { &EVERY_RAY };
    (rr_strip::strip_of(title) == Some(RrStrip::Temporal(0.0))).then_some(form)
}

fn replaced_by(title: &Shader) -> Option<&'static Program> {
    let program = of(title)?;
    if rayless::is(program) {
        return rayless::wanted().then_some(program);
    }
    let program = if rr_strip::strip_of(title).is_none() { program } else { for_ray_reconstruction(title)? };
    (taken(program) && (asked() || !generation::holds(program.hash))).then_some(program)
}

fn written(title: &Arc<Shader>, program: &Program, mut translated: Translated) -> Result<Shader, String> {
    if OF_A_RUN.iter().any(|one| std::ptr::eq(one, program)) {
        launch_runs::reads_its_launch(&mut translated.host)?;
    }
    Lists::read(program.lists).ok_or("its lists do not read")?.bind(&mut translated.host)?;
    if rayless::is(program) {
        rayless::reads_no_memory(&mut translated.host);
    }
    translated.host.dxil = program.code().to_vec();
    Ok(Shader {
        stage: title.stage,
        hash: title.hash.clone(),
        container: title.container.clone(),
        prune: None,
        fp16: 0,
        fixed_rows: true,
        effects: title.effects,
        carries: OnceLock::new(),
        translated: OnceLock::from(Some(Translated { replaced: true, code: Slot::InPlace(None), ..translated }.sealed())),
        original: OnceLock::from(title.clone()),
        quad: OnceLock::new(),
        lean: Default::default(),
    })
}

pub(in crate::pipeline) fn in_place_of(shaders: &[Arc<Shader>]) -> Option<[Arc<Shader>; 1]> {
    let [title] = shaders else { return None };
    let program = replaced_by(title)?;
    let ours = translate(&title.container, false, None, 0, true).and_then(|lists_form| written(title, program, lists_form));
    match ours {
        Ok(ours) => Some([Arc::new(ours)]),
        Err(why) => {
            tracing::warn!(hash = program.hash, %why, "pipelines: our own program is left out, the title's runs");
            None
        }
    }
}

fn title_of(ours: &Shader) -> Option<&Arc<Shader>> {
    ours.original.get().filter(|title| ours.fixed_rows && of(title).is_some())
}

pub(in crate::pipeline) fn among(shaders: &[Arc<Shader>]) -> bool {
    shaders.iter().any(|shader| title_of(shader).is_some())
}

pub(in crate::pipeline) fn runs(made: &HostPipeline) -> bool {
    matches!(made.stages.as_slice(), [stage] if title_of(&stage.shader).is_some() && stage.translated().replaced)
}

fn titles(made: &HostPipeline) -> Option<Box<HostPipeline>> {
    let [stage] = made.stages.as_slice() else { return None };
    let title = title_of(&stage.shader)?;
    HostPipeline::of_stages(std::slice::from_ref(title), None, false).ok().map(Box::new)
}

fn titles_of<'a>(p: &'a Pending, made: &HostPipeline) -> Option<&'a HostPipeline> {
    if p.titles.get().is_none() {
        let titles = titles(made);
        if titles.is_none() && pressure::deferred() {
            if p.finished() {
                pressure::take_deferred();
            }
            return None;
        }
        let _ = p.titles.set(titles);
    }
    p.titles.get()?.as_deref()
}

fn ours_is_wanted(title: &Shader) -> bool {
    let Some(program) = of(title) else { return false };
    if rayless::is(program) {
        return rayless::wanted();
    }
    here().contains(&program.hash) && program.lot.is_none_or(Lot::wanted)
}

fn made_beside(title: &Arc<Shader>, program: &Program) -> Result<HostPipeline, String> {
    let ours = translate(&title.container, false, None, 0, true).and_then(|lists_form| written(title, program, lists_form))?;
    HostPipeline::of_stages(&[Arc::new(ours)], None, false).map_err(|_| "the card's driver did not take it".to_owned())
}

fn the_light_may_rest() -> bool {
    LIGHT.wanted() && !LIGHT.turns.takes_turns() && !light_hold::wanted()
}

fn makes_the_one_at_rest(shader: &Arc<Shader>) {
    if !rested::asked() {
        return;
    }
    let title = title_of(shader).unwrap_or(shader);
    let Some(hash) = of(title).map(|program| program.hash) else { return };
    let wanted = |one: &&&AtRest| one.program.hash == hash && one.chain.asked() && one.made.get().is_none();
    let Some(wanted) = AT_REST.iter().find(wanted) else { return };
    if light_hold::is_of(hash) && !the_light_may_rest() {
        return;
    }
    if !may_rest(std::env::var(SWITCH).ok().as_deref(), crate::host::our_shaders_rest()) {
        tracing::info!(
            hash,
            "pipelines: it does not rest in the session after a lost card, the title's program runs on every picture ({SWITCH}=1: it \
             rests)"
        );
        return;
    }
    let since = Instant::now();
    match made_beside(title, &wanted.program) {
        Ok(made) => {
            let _ = wanted.made.set(made);
            let ms = since.elapsed().as_millis() as u64;
            tracing::info!(hash, ms, "pipelines: its picture can be made again from the one before, for the pictures at rest");
        }
        Err(why) => tracing::warn!(hash, %why, "pipelines: it does not rest, the title's program runs on every picture"),
    }
}

fn makes_every_ray(made: &HostPipeline) {
    if !SPREAD_RAYS.turns.takes_turns() || EVERY_RAY_MADE.get().is_some() || !raw(made) {
        return;
    }
    let Some(title) = title_of(&made.stages[0].shader) else { return };
    match made_beside(title, &EVERY_RAY) {
        Ok(made) => {
            let _ = EVERY_RAY_MADE.set(made);
        }
        Err(why) => tracing::warn!(%why, "DLSS Ray Reconstruction: {} takes no turns", SPREAD_RAYS.switch),
    }
}

fn makes_the_longer_noise(shader: &Arc<Shader>) {
    if shader.hash != LONGER_NOISE.hash || !beer::has(Part::LongerNoise) || LONGER_NOISE_MADE.get().is_some() {
        return;
    }
    match made_beside(title_of(shader).unwrap_or(shader), &LONGER_NOISE) {
        Ok(made) => {
            let _ = LONGER_NOISE_MADE.set(made);
            tracing::info!(
                hash = LONGER_NOISE.hash,
                "DLSS Ray Reconstruction: beer's reflections: the points that get a ray can be chosen with a noise of 256 pictures"
            );
        }
        Err(why) => tracing::warn!(
            hash = LONGER_NOISE.hash,
            %why,
            "DLSS Ray Reconstruction: beer's reflections: the points that get a ray stay chosen with the title's noise of 8 \
             pictures"
        ),
    }
}

fn settles_the_light(made: &HostPipeline) -> bool {
    runs(made) && made.stages[0].shader.hash == LOOKS_SHARED.hash
}

fn makes_the_one_with_shared_looks(made: &HostPipeline) {
    if !SHARED_LOOKS.wanted() || LOOKS_SHARED_MADE.get().is_some() || !settles_the_light(made) {
        return;
    }
    let title = title_of(&made.stages[0].shader).filter(|title| of(title).is_some_and(Program::fills));
    let Some(title) = title else { return };
    shares_the_looks(title, &LOOKS_SHARED, &LOOKS_SHARED_MADE);
    if LIGHT_AT_REST.made().is_some() {
        shares_the_looks(title, &LOOKS_SHARED_AT_REST, &LOOKS_SHARED_AT_REST_MADE);
    }
}

fn shares_the_looks(title: &Arc<Shader>, program: &Program, kept: &OnceLock<HostPipeline>) {
    match made_beside(title, program) {
        Ok(made) => {
            let _ = kept.set(made);
            tracing::info!(
                hash = program.hash,
                at_rest = std::ptr::eq(program, &LOOKS_SHARED_AT_REST),
                in_turns = SHARED_LOOKS.turns.takes_turns(),
                "pipelines: the lanes of a group share the looks around the places that come into view ({}: on by default, 0 off)",
                SHARED_LOOKS.switch
            );
        }
        Err(why) => tracing::warn!(
            hash = program.hash,
            %why,
            "pipelines: each lane looks around its own place that comes into view ({} is left out)",
            SHARED_LOOKS.switch
        ),
    }
}

fn makes_the_one_of_a_run(made: &HostPipeline) {
    if !LAUNCH_RUNS.wanted() || !runs(made) {
        return;
    }
    let shader = &made.stages[0].shader;
    let Some(at) = OF_A_RUN.iter().position(|one| one.hash == shader.hash) else { return };
    let (Some(title), None) = (title_of(shader), OF_A_RUN_MADE[at].get()) else { return };
    match made_beside(title, &OF_A_RUN[at]) {
        Ok(made) => {
            let _ = OF_A_RUN_MADE[at].set(made);
            tracing::info!(
                hash = OF_A_RUN[at].hash,
                in_turns = LAUNCH_RUNS.turns.takes_turns(),
                "pipelines: the launches that follow one another run as one ({}=1)",
                LAUNCH_RUNS.switch
            );
        }
        Err(why) => tracing::warn!(
            hash = OF_A_RUN[at].hash,
            %why,
            "pipelines: each launch runs alone ({}=1 is left out)",
            LAUNCH_RUNS.switch
        ),
    }
}

pub(in crate::pipeline) fn launches_run_together() -> bool {
    LAUNCH_RUNS.wanted() && LAUNCH_RUNS.turns.on()
}

pub(in crate::pipeline) fn of_a_run(made: &HostPipeline) -> Option<&'static HostPipeline> {
    if !launches_run_together() {
        return None;
    }
    let [stage] = made.stages.as_slice() else { return None };
    let at = OF_A_RUN.iter().position(|one| one.hash == stage.shader.hash)?;
    OF_A_RUN_MADE[at].get().filter(|_| runs(made))
}

fn with_shared_looks(made: &HostPipeline) -> Option<&'static HostPipeline> {
    LOOKS_SHARED_MADE.get().filter(|_| settles_the_light(made))
}

fn with_the_longer_noise(made: &HostPipeline) -> Option<&'static HostPipeline> {
    let [stage] = made.stages.as_slice() else { return None };
    LONGER_NOISE_MADE.get().filter(|_| stage.shader.hash == LONGER_NOISE.hash)
}

pub(super) fn was_made(p: &Pending, made: &HostPipeline, took: Duration) {
    let [stage] = made.stages.as_slice() else { return };
    makes_the_one_at_rest(&stage.shader);
    makes_the_longer_noise(&stage.shader);
    light_hold::makes_the_one_that_holds(&stage.shader);
    makes_every_ray(made);
    makes_the_one_with_shared_looks(made);
    makes_the_one_of_a_run(made);
    rayless::makes_the_one_for_rooms(&stage.shader);
    let ours = runs(made);
    if !ours && !ours_is_wanted(&stage.shader) {
        return;
    }
    if TURNS.takes_turns() || lot_in_turns(made).is_some() {
        titles_of(p, made);
    }
    of_this_turn(p, made);
    if pressure::deferred() {
        return;
    }
    let cut = every_program().find(|program| ours && program.hash == stage.shader.hash).and_then(Program::cut);
    tracing::info!(
        hash = %stage.shader.hash,
        ours,
        without = cut.map_or("", |cut| cut.switch),
        ms = took.as_millis() as u64,
        world_shown = crate::diag::capture::world_shown(),
        "pipelines: {}",
        if ours { "a program of our own is ready" } else { "the title's program runs in the place of ours" }
    );
}

fn filters_panes(made: &HostPipeline) -> bool {
    runs(made) && made.stages[0].shader.hash == PANES_FILTER.hash
}

fn lot_of(made: &HostPipeline) -> Option<&'static Lot> {
    let [stage] = made.stages.as_slice() else { return None };
    title_of(&stage.shader).and_then(|title| of(title)?.lot)
}

fn lot_in_turns(made: &HostPipeline) -> Option<&'static Lot> {
    static ANY: OnceLock<bool> = OnceLock::new();
    if !*ANY.get_or_init(|| LOTS.into_iter().chain([&RAY_PACKETS]).any(|lot| lot.turns.takes_turns())) {
        return None;
    }
    lot_of(made).filter(|lot| lot.turns.takes_turns())
}

fn of_these_panes<'a>(p: &'a Pending, made: &'a HostPipeline) -> &'a HostPipeline {
    let titles = titles_of(p, made);
    panes_program_made();
    let titles = titles.filter(|_| !(TURNS.on() && panes_have_every_ray()) || panes_keep_the_titles_filter());
    if p.finished() {
        panes_filtered(titles.is_none());
    }
    titles.unwrap_or(made)
}

fn raw(made: &HostPipeline) -> bool {
    let [stage] = made.stages.as_slice() else { return false };
    stage.translated().replaced && title_of(&stage.shader).is_some_and(|title| for_ray_reconstruction(title).is_some())
}

fn raw_reflections(ours: bool) {
    static TIMES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    TIMES[usize::from(ours)].fetch_add(1, Relaxed);
    let Ok(mut said) = SAID.try_lock() else { return };
    if said.is_some_and(|said| said.elapsed() < LINE_EVERY) {
        return;
    }
    *said = Some(Instant::now());
    let [titles, raw] = TIMES.each_ref().map(|times| times.swap(0, Relaxed));
    tracing::info!(
        raw,
        titles,
        few_rays_spread = SPREAD_RAYS.wanted(),
        "DLSS Ray Reconstruction: reflections on solid surfaces without the title's past images and last blur while it \
         denoises, with the title's own program otherwise ({}=0: always the title's; {}=0: a light that few rays meet \
         stays on their pixels alone)",
        RAW.switch,
        SPREAD_RAYS.switch
    );
}

fn ray_packets(ours: bool) {
    static TOLD: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
    PACKETS_BY[usize::from(ours)].fetch_add(1, Relaxed);
    let Ok(mut told) = TOLD.try_lock() else { return };
    let frame = turns::frame();
    let (since, first) = *told.get_or_insert_with(|| (Instant::now(), frame));
    let images = frame.wrapping_sub(first);
    if images == 0 || since.elapsed() < LINE_EVERY {
        return;
    }
    *told = Some((Instant::now(), frame));
    let [titles, ours] = PACKETS_BY.each_ref().map(|times| times.swap(0, Relaxed) as f64 / f64::from(images));
    tracing::info!(
        images,
        "pipelines: the rays put in packets {ours:.2} times an image by ours of 1,024 lanes and {titles:.2} by the title's \
         program ({}=0: by ours of 64 lanes, {}=0: always by the title's)",
        RAY_PACKETS.switch,
        RAYS.switch
    );
}

pub(super) fn of_this_turn<'a>(p: &'a Pending, made: &'a HostPipeline) -> &'a HostPipeline {
    let taken = taken_now(p, made);
    let counted = made.compute && RAY_PACKETS.wanted() && p.finished();
    if counted && lot_of(made).is_some_and(|lot| std::ptr::eq(lot, &RAY_PACKETS)) {
        ray_packets(runs(taken));
    }
    taken
}

fn taken_now<'a>(p: &'a Pending, made: &'a HostPipeline) -> &'a HostPipeline {
    if let Some(answers) = rayless::of_this_turn(p, made) {
        return answers;
    }
    if made.compute && asked_for(&PANES_FILTER) && filters_panes(made) {
        return of_these_panes(p, made);
    }
    if made.compute
        && beer::on(Part::LongerNoise)
        && let Some(longer) = with_the_longer_noise(made)
    {
        return longer;
    }
    if LIGHT.turns.on()
        && let Some(holds) = light_hold::of_this_turn(made)
    {
        return holds;
    }
    if made.compute
        && TURNS.on()
        && LIGHT.turns.on()
        && SHARED_LOOKS.turns.on()
        && let Some(shared) = with_shared_looks(made)
    {
        return shared;
    }
    let of_smaller_reflections = made.dispatch.named.is(Named::REFLECTION_HITS);
    let lot = if made.compute { lot_in_turns(made) } else { None };
    if !made.compute || !(of_smaller_reflections || TURNS.takes_turns() || lot.is_some()) {
        return made;
    }
    let titles = titles_of(p, made);
    let ours = TURNS.on() && lot.is_none_or(|lot| lot.turns.on()) && !(of_smaller_reflections && full_resolution());
    if of_smaller_reflections && raw(made) {
        let ours = ours && RAW.turns.on() && denoising();
        if p.finished() {
            raw_reflections(ours);
        }
        return match ours {
            false => titles.unwrap_or(made),
            true if SPREAD_RAYS.turns.on() => made,
            true => EVERY_RAY_MADE.get().unwrap_or(made),
        };
    }
    if ours { made } else { titles.unwrap_or(made) }
}
