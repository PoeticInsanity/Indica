// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

mod passes;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

use super::Ready;
use super::guides::{GUIDE_FORMAT, depth_read};
use super::hit;
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::submission::descriptor::View;
use passes::{Kept, Launch, Program, Seen, Told, WORDS};

pub const SWITCH: &str = "COROQ_RR_BEER";
pub const SETTING: &str = "COROQ_RR_RT_BLEND";
pub const WORD: &str = coroq_shader::emit::RAW_FOR_EVERY_POINT;
pub const AVERAGE: &str = "COROQ_RR_BEER_AVERAGE";

pub(crate) type Place = (usize, u64);

const NOT_DECIDED: u8 = 0;
const ARMED: u8 = 1;
const REFUSED: u8 = 2;
const NOT_IN_THIS_RUN: u8 = 3;

const LATELY: u64 = 1;
const LINE_EVERY: u64 = 5;
const LONG_REST: u64 = 300;
const NOT_ASKED_FOR: &str = "no image went to Ray Reconstruction lately: another upscaler, a menu or a loading screen";

pub const BLUR_OF_ITS_IMAGES: i32 = -1;
const BLUR_AT: u32 = 0x298;

static WHOLE: Turns = Turns::of(SWITCH);
static RAW_NOW: AtomicBool = AtomicBool::new(false);
static STANDS: AtomicU8 = AtomicU8::new(NOT_DECIDED);
static AVERAGE_CHOSEN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Part {
    Noise,
    Cull,
    Opaque,
    Glass,
    Water,
    Guides,
    WaterGuides,
    GlassGuides,
    LongerNoise,
}

const PARTS: [(&str, &str); 9] = [
    ("COROQ_RR_BEER_NOISE", "a new direction for each point and each picture"),
    ("COROQ_RR_BEER_CULL", "a ray for every point"),
    ("COROQ_RR_BEER_OPAQUE", "the reflections of the ground without history"),
    ("COROQ_RR_BEER_GLASS", "the reflections of the panes without history"),
    ("COROQ_RR_BEER_WATER", "the reflections of the water without history"),
    ("COROQ_RR_BEER_GUIDES", "how far the rays went"),
    ("COROQ_RR_BEER_WATER_GUIDES", "the surface of the water in the guides"),
    ("COROQ_RR_BEER_GLASS_GUIDES", "the surface of the panes in the guides"),
    ("COROQ_RR_BEER_LONGER_NOISE", "which points of a rough surface get a ray, drawn anew over 256 pictures and not 8"),
];

fn asks(value: Option<&str>) -> bool {
    value.is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

fn left_on(value: Option<&str>) -> bool {
    value.is_none_or(|value| !matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
}

pub fn by_hand(value: Option<&str>) -> Option<bool> {
    value.filter(|value| !value.trim().is_empty()).map(|value| asks(Some(value)))
}

fn average_by_hand() -> Option<bool> {
    static HAND: OnceLock<Option<bool>> = OnceLock::new();
    *HAND.get_or_init(|| by_hand(std::env::var(AVERAGE).ok().as_deref()))
}

pub fn average(chosen: bool) {
    if AVERAGE_CHOSEN.swap(chosen, Relaxed) != chosen && armed() {
        tracing::info!(
            on = chosen,
            "DLSS Ray Reconstruction: beer's reflections: the average of a dull surface's rays, from this moment on, by the setting"
        );
    }
}

pub fn average_chosen() -> bool {
    AVERAGE_CHOSEN.load(Relaxed)
}

pub(crate) fn averages() -> bool {
    static TURNS: Turns = Turns::of(AVERAGE);
    average_by_hand().unwrap_or_else(average_chosen) && TURNS.on()
}

fn chosen(by_hand: Option<bool>, setting: Option<&str>) -> (bool, &'static str) {
    let set = setting.is_some_and(|word| word.trim().eq_ignore_ascii_case(WORD));
    by_hand.map_or((set, SETTING), |on| (on, if set || on { SWITCH } else { SETTING }))
}

fn asked_by() -> (bool, &'static str) {
    static ASKED: OnceLock<(bool, &str)> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let [hand, setting] = [SWITCH, SETTING].map(|name| std::env::var(name).ok());
        let (on, by) = chosen(self::by_hand(hand.as_deref()), setting.as_deref());
        if !on && by == SWITCH {
            tracing::info!(
                "DLSS Ray Reconstruction: beer's reflections are off: {SWITCH} says so, and it wins over the setting \
                 ({SETTING}={WORD})"
            );
        }
        (on, by)
    })
}

pub fn asked() -> bool {
    asked_by().0
}

pub fn may_arm() -> Result<(), &'static str> {
    use crate::pipeline::translator::{Translator, chosen};
    use crate::presentation::upscale::dlss;
    if !crate::raytracing::structures::traces_for_the_title() {
        return Err("ray tracing is off");
    }
    if !super::asked() {
        return Err("Ray Reconstruction is not chosen");
    }
    if dlss::upscaler() != dlss::DLSS {
        return Err("another upscaler than DLSS is chosen");
    }
    if chosen() != Translator::Current {
        return Err("the rewritten translator does not make its programs (COROQ_TRANSLATOR=next)");
    }
    if crate::host::compute_queue::enabled() {
        return Err("the reflections are recorded apart (COROQ_COMPUTE_QUEUE)");
    }
    Ok(())
}

pub fn leave_out(why: &str) {
    STANDS.store(NOT_IN_THIS_RUN, Relaxed);
    let by = asked_by().1;
    tracing::warn!("DLSS Ray Reconstruction: beer's reflections are not in this run: {why} (asked by {by}; needs a restart)");
}

pub fn arm(title: Result<(), String>) {
    let by = asked_by().1;
    match title {
        Ok(()) => {
            let left_out: Vec<_> = PARTS.iter().zip(parts()).filter(|(_, on)| !**on).map(|((switch, _), _)| *switch).collect();
            STANDS.store(ARMED, Relaxed);
            tracing::info!(
                ?left_out,
                "DLSS Ray Reconstruction: beer's reflections: a ray for every point, at full size, given as they are: {}. \
                 While Ray Reconstruction does not denoise, the title's own filters are back (asked by {by}; {SWITCH} wins \
                 over {SETTING}={WORD}, the setting; needs a restart)",
                PARTS.map(|(switch, what)| format!("{what} ({switch})")).join(", ")
            );
            if averages() {
                tracing::info!(
                    "DLSS Ray Reconstruction: beer's reflections: a point of a dull surface shows the average of the rays of its \
                     own surface around it, no wider than the surface spreads what it reflects: 9 by 9 points, then one in four of \
                     17 by 17 where it spreads its light wider than that: less grain, softer reflections ({AVERAGE})"
                );
            }
        }
        Err(why) => {
            tracing::warn!("DLSS Ray Reconstruction: beer's reflections are refused, nothing of them runs: {why} (asked by {by})");
            STANDS.store(REFUSED, Relaxed);
        }
    }
}

pub fn armed() -> bool {
    STANDS.load(Relaxed) == ARMED
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    NotAsked,
    NotInThisRun,
    Refused,
    Rests,
    Draws,
}

pub fn standing() -> Standing {
    match STANDS.load(Relaxed) {
        ARMED if raw_now() => Standing::Draws,
        ARMED => Standing::Rests,
        REFUSED => Standing::Refused,
        NOT_IN_THIS_RUN => Standing::NotInThisRun,
        _ => Standing::NotAsked,
    }
}

fn parts() -> &'static [bool; PARTS.len()] {
    static ON: OnceLock<[bool; PARTS.len()]> = OnceLock::new();
    ON.get_or_init(|| PARTS.map(|(switch, _)| left_on(std::env::var(switch).ok().as_deref())))
}

pub(crate) fn has(part: Part) -> bool {
    armed() && parts()[part as usize]
}

pub(crate) fn raw_now() -> bool {
    RAW_NOW.load(Relaxed)
}

pub fn image_begins() -> Option<bool> {
    if !armed() {
        return None;
    }
    let raw = super::denoise::denoising() && WHOLE.on();
    let (was, now) = (RAW_NOW.swap(raw, Relaxed), crate::submission::frame::current());
    let mut rest = REST.lock().unwrap_or_else(PoisonError::into_inner);
    if raw {
        if let Some(images) = rest.ends(now) {
            tracing::info!(
                images,
                "DLSS Ray Reconstruction: beer's reflections are back, after this many images with the title's own filters"
            );
        }
    } else if was {
        rest.goes_on(now);
        say_the_rest(rest.why.unwrap_or(NOT_ASKED_FOR));
    }
    Some(raw)
}

pub(crate) fn drawn_in(block: Option<(u64, u32)>) -> bool {
    static SAID: AtomicBool = AtomicBool::new(false);
    let told = block.and_then(|(at, len)| hit::read_word(at, len, BLUR_AT));
    told.map(|blur| blur as i32 == BLUR_OF_ITS_IMAGES).unwrap_or_else(|| {
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                "DLSS Ray Reconstruction: beer's reflections: an image does not tell whether the title filters it, the choice of \
                 the moment stands (said once)"
            );
        }
        raw_now()
    })
}

pub(crate) fn on(part: Part) -> bool {
    does(part) && raw_now()
}

pub(crate) fn does(part: Part) -> bool {
    static TURNS: [Turns; PARTS.len()] = [
        Turns::of(PARTS[0].0),
        Turns::of(PARTS[1].0),
        Turns::of(PARTS[2].0),
        Turns::of(PARTS[3].0),
        Turns::of(PARTS[4].0),
        Turns::of(PARTS[5].0),
        Turns::of(PARTS[6].0),
        Turns::of(PARTS[7].0),
        Turns::of(PARTS[8].0),
    ];
    has(part) && TURNS[part as usize].on()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Follows {
    Cull,
    WaterRays,
    Resolve,
    Glass,
    Water,
    Trace,
    DrawnTrace,
}

const FOLLOWED: [&str; 7] = ["cull", "rays of the water", "ground", "panes", "water", "filter", "filter drawn"];

const CULL: u64 = 0x03e3_e267_83a5_799b;
const RAYS_OF_THE_WATER: [u64; 2] = [0x0494_59e0_c78e_0d50, 0x1127_6d0c_8bbe_180a];
const RESOLVE: u64 = 0x4031_c6c0_5fa7_ec48;
const RESOLVE_OF_PANES: u64 = 0x1069_ceb5_74bc_92ca;
const RESOLVE_OF_WATER: u64 = 0x441c_0b39_40dd_fa2d;
const FILTER: u64 = 0x6338_1c32_50b2_87fa;
const FILTER_DRAWN: [u64; 2] = [0xb0b1_3939_3368_8a5a, 0x791a_92af_b55b_daf6];

pub(crate) fn follows(program: u64) -> Option<Follows> {
    Some(match program {
        CULL => Follows::Cull,
        RESOLVE => Follows::Resolve,
        RESOLVE_OF_PANES => Follows::Glass,
        RESOLVE_OF_WATER => Follows::Water,
        FILTER => Follows::Trace,
        _ if RAYS_OF_THE_WATER.contains(&program) => Follows::WaterRays,
        _ if FILTER_DRAWN.contains(&program) => Follows::DrawnTrace,
        _ => return None,
    })
}

pub(crate) fn filters_in_a_draw(program: &str) -> bool {
    crate::host::middle::hashed(program).and_then(follows) == Some(Follows::DrawnTrace)
}

pub(crate) const FRAME: Place = (0, 129);
pub(crate) const CULL_WORDS: Place = (1, 9);
pub(crate) const GROUND: Ground = Ground {
    samples: (1, 6),
    eye_and_ray: (1, 5),
    material: (1, 12),
    exposure: (0, 86),
    scales: (0, 22),
    outputs: [(1, 15), (1, 17)],
    tiles: [(1, 13), (1, 14)],
};
pub(crate) const LAYER: Layer =
    Layer { samples: (1, 9), owners: (1, 5), distance: (1, 2), outputs: [(1, 10), (1, 11)], panes: (0, 117) };
pub(crate) const WATER_SURFACE: [Place; 2] = [(1, 9), (1, 3)];
pub(crate) const FILTERED: Traced = Traced { distance: (1, 2), owners: (1, 4), camera: (1, 11) };
pub(crate) const FILTERED_DRAWN: Traced = Traced { distance: (1, 1), owners: (1, 4), camera: (1, 12) };
pub(crate) const CAMERA_BYTES: u64 = 480;
pub(crate) const FRAME_BYTES: u64 = 0x268;

pub(crate) struct Ground {
    pub(crate) samples: Place,
    pub(crate) eye_and_ray: Place,
    pub(crate) material: Place,
    pub(crate) exposure: Place,
    pub(crate) scales: Place,
    pub(crate) outputs: [Place; 2],
    pub(crate) tiles: [Place; 2],
}

pub(crate) struct Layer {
    pub(crate) samples: Place,
    pub(crate) owners: Place,
    pub(crate) distance: Place,
    pub(crate) outputs: [Place; 2],
    pub(crate) panes: Place,
}

pub(crate) struct Traced {
    pub(crate) distance: Place,
    pub(crate) owners: Place,
    pub(crate) camera: Place,
}

struct Count {
    ran: [AtomicU64; FOLLOWED.len()],
    followed: [AtomicU64; FOLLOWED.len()],
    others: [AtomicU64; 2],
}

static COUNT: Count = Count {
    ran: [const { AtomicU64::new(0) }; FOLLOWED.len()],
    followed: [const { AtomicU64::new(0) }; FOLLOWED.len()],
    others: [const { AtomicU64::new(0) }; 2],
};

static RAYS_KEPT_AT: AtomicU64 = AtomicU64::new(0);

fn rays_kept_lately() -> bool {
    let at = RAYS_KEPT_AT.load(Relaxed);
    at != 0 && (crate::submission::frame::current() + 1).saturating_sub(at) <= LATELY
}

pub(crate) fn ran(program: Follows) {
    COUNT.ran[program as usize].fetch_add(1, Relaxed);
}

pub(crate) fn followed(program: Follows, how: Result<(), &'static str>) {
    static SAID: Mutex<Vec<(usize, &'static str)>> = Mutex::new(Vec::new());
    let Err(why) = how else {
        COUNT.followed[program as usize].fetch_add(1, Relaxed);
        return;
    };
    let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    if !said.contains(&(program as usize, why)) {
        said.push((program as usize, why));
        tracing::warn!(
            after = FOLLOWED[program as usize],
            why,
            "DLSS Ray Reconstruction: a pass of beer's was left out, the title's own result stays (each reason said once)"
        );
    }
}

pub(crate) struct Resolved<'a> {
    pub(crate) samples: &'a View,
    pub(crate) averaged_by: Option<&'a View>,
    pub(crate) material: &'a View,
    pub(crate) exposure: &'a View,
    pub(crate) scales: u64,
    pub(crate) frame: u64,
    pub(crate) outputs: [Option<&'a View>; 2],
    pub(crate) size: [u32; 2],
}

pub(crate) struct Layered<'a> {
    pub(crate) samples: &'a View,
    pub(crate) owners: &'a View,
    pub(crate) outputs: [Option<&'a View>; 2],
    pub(crate) distance: Option<&'a View>,
    pub(crate) panes: Option<&'a View>,
    pub(crate) size: [u32; 2],
}

pub(crate) fn active_size(whole: [u32; 2], told: Option<[f32; 2]>) -> Option<[u32; 2]> {
    let last = || super::last_render().map(|render| render.map(|side| side as f32));
    hit::active_size(whole, told.or_else(last), true)
}

fn words(given: &[u32]) -> [u32; WORDS] {
    std::array::from_fn(|n| given.get(n).copied().unwrap_or(0))
}

fn two<'a>(outputs: [Option<&'a View>; 2]) -> Result<[Option<Seen<'a>>; 2], &'static str> {
    if outputs[0].is_none() {
        return Err("what it writes is not there");
    }
    Ok(outputs.map(|view| view.map(Seen::Title)))
}

pub(crate) fn keep_rays(list: &HostList, titles: &View, size: [u32; 2]) -> Result<(), &'static str> {
    let keep = Launch {
        program: Program::Rays,
        words: words(&size),
        reads: &[],
        writes: &[Some(Seen::Title(titles)), Some(Seen::Kept(Kept::Rays))],
        raw: [0; 2],
        size,
    };
    passes::record(list, "layer: beer's reflections, the rays kept", &[keep])?;
    RAYS_KEPT_AT.store(crate::submission::frame::current() + 1, Relaxed);
    Ok(())
}

pub(crate) fn resolve(list: &HostList, given: &Resolved<'_>) -> Result<(), &'static str> {
    if !rays_kept_lately() {
        return Err("the rays of this picture were not kept");
    }
    let onto = two(given.outputs)?;
    let [width, height] = given.size;
    let has_second = u32::from(onto[1].is_some());
    let averages = given.averaged_by.is_some();
    let between = [Some(Seen::Kept(Kept::Averaged))];
    let mut reads = vec![Seen::Title(given.samples), Seen::Kept(Kept::Rays), Seen::Title(given.material), Seen::Title(given.exposure)];
    reads.extend(given.averaged_by.into_iter().flat_map(|eye_and_ray| [Seen::Title(eye_and_ray), Seen::Kept(Kept::Distance)]));
    let mut read_again = reads.clone();
    read_again[0] = Seen::Kept(Kept::Averaged);
    let mut launches = vec![Launch {
        program: if averages { Program::Average } else { Program::Energy },
        words: words(&[width, height, if averages { 0 } else { has_second }]),
        reads: &reads,
        writes: if averages { &between[..] } else { &onto[..] },
        raw: [given.scales, given.frame],
        size: given.size,
    }];
    if averages {
        launches.push(Launch {
            program: Program::Wider,
            words: words(&[width, height, has_second]),
            reads: &read_again,
            writes: &onto,
            raw: [0; 2],
            size: given.size,
        });
    }
    if does(Part::Opaque) {
        passes::record(list, "layer: beer's reflections, the ground", &launches)?;
    }
    Ok(())
}

pub(crate) fn keep_trace(
    list: &HostList,
    [distance, owners]: [&View; 2],
    camera: u64,
    size: [u32; 2],
) -> Result<(), &'static str> {
    let keep = Launch {
        program: Program::Trace,
        words: words(&size),
        reads: &[Seen::Title(distance), Seen::Title(owners)],
        writes: &[Some(Seen::Kept(Kept::Distance)), Some(Seen::Kept(Kept::Owners))],
        raw: [camera, 0],
        size,
    };
    passes::record(list, "layer: beer's reflections, how far the rays went", &[keep])
}

pub(crate) fn keep_water(list: &HostList, [surface, depth]: [&View; 2], frame: u64, size: [u32; 2]) -> Result<(), &'static str> {
    let keep = Launch {
        program: Program::WaterSurface,
        words: words(&size),
        reads: &[Seen::Title(surface), Seen::Title(depth)],
        writes: &[Some(Seen::Kept(Kept::WaterSurface)), Some(Seen::Kept(Kept::WaterDepth))],
        raw: [frame, 0],
        size,
    };
    passes::record(list, "layer: beer's reflections, the water's surface kept", &[keep])
}

pub(crate) fn layer(list: &HostList, given: &Layered<'_>) -> Result<(), &'static str> {
    let [width, height] = given.size;
    let panes = given.panes.is_some();
    let mut launches = Vec::with_capacity(2);
    let outputs = two(given.outputs)?;
    let reads = [Seen::Title(given.samples), Seen::Title(given.owners)];
    if does(if panes { Part::Glass } else { Part::Water }) {
        launches.push(Launch {
            program: Program::Layers,
            words: words(&[width, height, u32::from(outputs[1].is_some())]),
            reads: &reads,
            writes: &outputs,
            raw: [0; 2],
            size: given.size,
        });
    }
    let guided = does(Part::Guides) && does(if panes { Part::GlassGuides } else { Part::WaterGuides });
    let kept: Option<(Program, Vec<Seen<'_>>, &[Option<Seen<'_>>])> = match (given.distance.filter(|_| guided), given.panes) {
        (Some(distance), Some(panes)) => Some((
            Program::Glass,
            vec![Seen::Title(panes), Seen::Title(distance), Seen::Title(given.owners)],
            &[Some(Seen::Kept(Kept::GlassLayer)), Some(Seen::Kept(Kept::GlassDistance)), Some(Seen::Kept(Kept::GlassOwners))],
        )),
        (Some(distance), None) => Some((
            Program::WaterRays,
            vec![Seen::Title(distance), Seen::Title(given.owners)],
            &[Some(Seen::Kept(Kept::WaterDistance)), Some(Seen::Kept(Kept::WaterOwners))],
        )),
        (None, _) => None,
    };
    if let Some((program, reads, writes)) = &kept {
        launches.push(Launch { program: *program, words: words(&given.size), reads, writes, raw: [0; 2], size: given.size });
    }
    if launches.is_empty() {
        return Ok(());
    }
    let said = if panes { "layer: beer's reflections, the panes" } else { "layer: beer's reflections, the water" };
    passes::record(list, said, &launches)
}

pub(crate) fn evaluated(list: &HostList, guides: &Ready, f: &hit::Frame<'_>, jitter: [f32; 2]) -> Option<*mut std::ffi::c_void> {
    let texture = |given: &*mut std::ffi::c_void| unsafe { ID3D12Resource::from_raw_borrowed(given) }.cloned();
    let made = || -> Result<ID3D12Resource, &'static str> {
        let [normals, specular, diffuse] = [&guides.normals, &guides.specular, &guides.diffuse].map(texture);
        let (Some(normals), Some(specular), Some(diffuse)) = (normals, specular, diffuse) else {
            return Err("one of the guides is not there");
        };
        let depth = Seen::Own(f.depth, depth_read(f.depth, f.render).ok_or("the title's depth cannot be read")?);
        let [normals, specular, diffuse] = [&normals, &specular, &diffuse].map(|guide| Seen::Own(guide, GUIDE_FORMAT));
        let [width, height] = f.render;
        let of = |program, reads, writes| Launch {
            program,
            words: words(&[width, height, jitter[0].to_bits(), jitter[1].to_bits()]),
            reads,
            writes,
            raw: [0; 2],
            size: f.render,
        };
        let hit = Seen::Kept(Kept::Hit);
        let reads = (
            [normals, Seen::Kept(Kept::Distance), Seen::Kept(Kept::Owners), depth],
            [
                Seen::Kept(Kept::WaterSurface),
                Seen::Kept(Kept::WaterDepth),
                depth,
                Seen::Kept(Kept::WaterDistance),
                Seen::Kept(Kept::WaterOwners),
            ],
            [Seen::Kept(Kept::GlassLayer), depth, Seen::Kept(Kept::GlassDistance), Seen::Kept(Kept::GlassOwners)],
        );
        let writes = ([Some(hit)], [Some(specular), Some(normals), Some(hit)], [Some(specular), Some(normals), Some(hit), Some(diffuse)]);
        let mut launches = vec![of(Program::Distance, &reads.0[..], &writes.0[..])];
        if does(Part::WaterGuides) {
            launches.push(of(Program::WaterGuides, &reads.1[..], &writes.1[..]));
        }
        if does(Part::GlassGuides) {
            launches.push(of(Program::GlassGuides, &reads.2[..], &writes.2[..]));
        }
        passes::record(list, "layer: beer's reflections, the guides", &launches)?;
        passes::hit().ok_or("the hit distance is not there")
    };
    match made() {
        Ok(hit) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::info!(
                    render = format_args!("{}x{}", f.render[0], f.render[1]),
                    "DLSS Ray Reconstruction: beer's guides given: the reflections' hit distance, the water and the panes"
                );
            }
            if let Some(told) = passes::ends(list) {
                REPORT.lock().unwrap_or_else(PoisonError::into_inner).add(told, f.render);
            }
            Some(hit.as_raw())
        }
        Err(why) => {
            static SAID: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
            let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
            if !said.contains(&why) {
                said.push(why);
                tracing::warn!(why, "DLSS Ray Reconstruction: beer's guides were not given (each reason said once)");
            }
            passes::forgets(list);
            None
        }
    }
}

#[derive(Debug, Default)]
struct Rest {
    since: Option<u64>,
    why: Option<&'static str>,
    warned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Says {
    Nothing,
    Rests,
    Long,
}

static REST: Mutex<Rest> = Mutex::new(Rest { since: None, why: None, warned: false });

impl Rest {
    fn goes_on(&mut self, now: u64) -> Says {
        let Some(since) = self.since else {
            self.since = Some(now);
            return Says::Rests;
        };
        if now.saturating_sub(since) > LONG_REST && !std::mem::replace(&mut self.warned, true) {
            return Says::Long;
        }
        Says::Nothing
    }

    fn ends(&mut self, now: u64) -> Option<u64> {
        std::mem::take(self).since.map(|since| now.saturating_sub(since))
    }
}

fn say_the_rest(why: &str) {
    tracing::info!(
        why,
        "DLSS Ray Reconstruction: beer's reflections rest, the title's own filters clean the reflections until they are back"
    );
}

pub(crate) fn rests(list: &HostList, why: Option<&'static str>) -> bool {
    if !armed() {
        return false;
    }
    if let Some(why) = why {
        let filtered = !raw_now();
        COUNT.others[usize::from(filtered)].fetch_add(1, Relaxed);
        let mut rest = REST.lock().unwrap_or_else(PoisonError::into_inner);
        rest.why = Some(why);
        match if filtered { rest.goes_on(crate::submission::frame::current()) } else { Says::Nothing } {
            Says::Nothing => {}
            Says::Rests => say_the_rest(why),
            Says::Long => tracing::warn!(
                why,
                "DLSS Ray Reconstruction: beer's reflections have rested for more than {LONG_REST} images, the title's own \
                 filters clean the reflections meanwhile"
            ),
        }
    }
    passes::forgets(list)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Report {
    pictures: u64,
    stale: u64,
    resolved: u64,
    black: u64,
    without_word: u64,
    averaged: u64,
    averaged_again: u64,
    last: Option<(Told, [u32; 2])>,
}

impl Report {
    const NOTHING: Report = Report {
        pictures: 0,
        stale: 0,
        resolved: 0,
        black: 0,
        without_word: 0,
        averaged: 0,
        averaged_again: 0,
        last: None,
    };

    fn add(&mut self, told: Told, render: [u32; 2]) {
        self.pictures += 1;
        self.stale += u64::from(told.stale);
        self.resolved += u64::from(told.resolved);
        self.black += u64::from(told.black);
        self.without_word += u64::from(told.without_word);
        self.averaged += u64::from(told.averaged);
        self.averaged_again += u64::from(told.averaged_again);
        self.last = Some((told, render));
    }

    fn each_time(&self, points: u64) -> f64 {
        points as f64 / self.resolved.max(1) as f64
    }
}

static REPORT: Mutex<Report> = Mutex::new(Report::NOTHING);

pub(crate) fn second(frames: f64) {
    static SECONDS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !armed() {
        return;
    }
    passes::made_ahead();
    let frames = FRAMES.fetch_add(frames as u64, Relaxed) + frames as u64;
    if !(SECONDS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        return;
    }
    FRAMES.store(0, Relaxed);
    let each = |times: u64| times as f64 / frames.max(1) as f64;
    let taken = |counts: &[AtomicU64; FOLLOWED.len()]| counts.each_ref().map(|count| count.swap(0, Relaxed));
    let (ran, followed) = (taken(&COUNT.ran), taken(&COUNT.followed));
    let programs = FOLLOWED.iter().zip(ran.iter().zip(followed));
    let programs: Vec<_> = programs.map(|(what, (&ran, done))| format!("{what} {:.2}/{:.2}", each(done), each(ran))).collect();
    let [without_any_filter, filtered_by_the_title] = COUNT.others.each_ref().map(|count| count.swap(0, Relaxed));
    let report = std::mem::replace(&mut *REPORT.lock().unwrap_or_else(PoisonError::into_inner), Report::NOTHING);
    tracing::info!(
        target: "coroq_gpu::host",
        pictures = report.pictures,
        filtered_by_the_title,
        without_any_filter,
        black_points = format_args!("{:.1}", report.each_time(report.black)),
        points_the_title_gives_no_reflection_ray = format_args!("{:.1}", report.each_time(report.without_word)),
        points_averaged = format_args!("{:.1}", report.each_time(report.averaged)),
        points_averaged_again = format_args!("{:.1}", report.each_time(report.averaged_again)),
        resolved = report.resolved,
        without_distance = report.stale,
        last = ?report.last,
        "beer's reflections, per frame: followed/run by the title: {}",
        programs.join(", ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beer_is_off_unless_it_is_asked_for_and_its_parts_on_unless_left_out() {
        assert!(asks(Some("1")) && asks(Some(" On ")));
        assert!([None, Some(""), Some("0"), Some("off"), Some("2")].iter().all(|value| !asks(*value)));
        assert!(left_on(None) && left_on(Some("1")) && !left_on(Some("0")) && !left_on(Some(" OFF ")));
        assert_eq!(PARTS.map(|(switch, _)| switch)[Part::GlassGuides as usize], "COROQ_RR_BEER_GLASS_GUIDES");
        assert_eq!(PARTS[Part::LongerNoise as usize].0, "COROQ_RR_BEER_LONGER_NOISE");
        assert_eq!(FOLLOWED[Follows::DrawnTrace as usize], "filter drawn");
    }

    #[test]
    fn each_program_of_the_title_s_is_followed_by_its_own_pass() {
        use coroq_shader::emit::rr_raw;
        assert_eq!(follows(rr_raw::CULL), Some(Follows::Cull));
        assert_eq!([rr_raw::WATER, rr_raw::WATER_SCREEN].map(follows), [Some(Follows::WaterRays); 2]);
        assert_eq!(follows(rr_raw::OPAQUE), None);
        let resolve = format!("{RESOLVE:016x}");
        assert_eq!((hit::view(&resolve), hit::measured(&resolve)), (Some(GROUND.eye_and_ray), hit::MeasuredFrom::TheEye));
        assert_eq!(follows(0x3499_2f2b_65a7_89a5), None);
    }

    #[test]
    fn the_variable_decides_over_the_setting_and_the_log_names_the_one_that_did() {
        let of = |hand: Option<&str>, setting| chosen(by_hand(hand), setting);
        for nothing in [None, Some(""), Some(" ")] {
            assert_eq!([None, Some("strip"), Some("raw")].map(|word| of(nothing, word).0), [false; 3]);
            assert_eq!([Some("sharp"), Some(" Sharp ")].map(|word| of(nothing, word)), [(true, SETTING); 2]);
        }
        assert_eq!([None, Some("strip"), Some("sharp")].map(|word| of(Some("1"), word)), [(true, SWITCH); 3]);
        assert_eq!(of(Some("0"), Some("sharp")), (false, SWITCH));
        assert_eq!([None, Some("raw")].map(|word| of(Some("0"), word).0), [false; 2]);
    }

    #[test]
    fn each_image_says_itself_whether_beer_draws_it() {
        let of = |blur: i32| {
            let mut block = vec![0u8; FRAME_BYTES as usize + 0x100];
            block[BLUR_AT as usize..][..4].copy_from_slice(&blur.to_le_bytes());
            block
        };
        let drawn = |block: &[u8]| drawn_in(Some((block.as_ptr() as u64, block.len() as u32)));
        for choice_of_the_moment in [false, true] {
            RAW_NOW.store(choice_of_the_moment, Relaxed);
            assert!(drawn(&of(BLUR_OF_ITS_IMAGES)));
            assert_eq!([0, 1, 2, 16].map(|blur| drawn(&of(blur))), [false; 4]);
            assert_eq!(drawn_in(None), choice_of_the_moment, "it does not say");
            assert_eq!(drawn(&of(BLUR_OF_ITS_IMAGES)[..BLUR_AT as usize]), choice_of_the_moment, "nor does a shorter block");
        }
        RAW_NOW.store(false, Relaxed);
    }

    #[test]
    fn a_rest_is_said_once_at_its_start_and_once_when_it_lasts() {
        let mut rest = Rest::default();
        assert_eq!((rest.ends(39), rest.goes_on(40)), (None, Says::Rests));
        let said: Vec<_> = (1..=1000).map(|n| (n, rest.goes_on(40 + n))).filter(|(_, says)| *says != Says::Nothing).collect();
        assert_eq!(said, [(LONG_REST + 1, Says::Long)]);
        assert_eq!((rest.ends(1041), rest.why), (Some(1001), None));
        assert_eq!((rest.ends(1042), rest.goes_on(1050)), (None, Says::Rests), "the next one is said again");
    }

    #[test]
    fn the_report_adds_up_what_the_passes_told() {
        let mut report = Report::NOTHING;
        let told = Told { black: 3, without_word: 2, resolved: 1, stale: true, ..Default::default() };
        report.add(told, [64, 32]);
        report.add(Told { stale: false, ..told }, [64, 32]);
        assert_eq!((report.pictures, report.stale, report.black, report.without_word, report.resolved), (2, 1, 6, 4, 2));
        report.add(Told { black: 9, without_word: 6, resolved: 3, ..Default::default() }, [64, 32]);
        assert_eq!([report.each_time(report.black), report.each_time(report.without_word)], [3.0, 2.0], "after a pause too");
        assert_eq!(Report::NOTHING.each_time(0), 0.0);
    }
}
