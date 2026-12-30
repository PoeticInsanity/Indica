// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod foreseen;
mod slows;
pub(super) mod traced;
mod turn;

#[cfg(test)]
pub(super) mod tests;

use std::array::from_fn;
use std::borrow::Cow;
use std::cmp::Reverse;
use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::next_body::Follow;
use super::room::{Held, nothing_twice};
use super::{Block, ByHand, CameraStep, Given, Goes, Image, Lens, Next, Patch, Seen, Sight, Stance, UNTURNED, Way, Why};
use crate::diag::turns::Turns;
use crate::host::{FastMap, FastSet};
use crate::presentation::middle_image::{self, SORTED_AHEAD, SORTED_MOST, SORTED_SPARE};
pub(crate) use foreseen::{Foreseen, Foresight, Went, as_it_went};
pub(crate) use slows::Slows;
pub(super) use turn::{angle, carried};
use turn::{Spin, Turn, V, Wide, column, dot, into_view, into_world, narrow, spun, wide};

pub(super) const BLOCK: u32 = 18;
const SUN: u32 = 78;
const LENS: u32 = 90;
const SPRITES: u32 = 148;
const WATERLINE: u32 = 200;
const SHADOWS: u32 = 14;
pub(super) const LAMPS: u32 = 33;
const HAZE: u32 = 258;
const DIRECTIONS: u32 = 286;
pub(super) const CULL: u32 = 797;
const CULL_VIEW: usize = 0x0C;
const CULL_PLACE: usize = 0x3C;
const CULL_LENS: usize = 0x4C;
const CULL_PRODUCT: usize = 0x8C;
const CULL_TILE: usize = 0xCC;
const CULL_EYE: usize = 0xE8;
pub(super) const CULL_END: usize = 0xF4;
const VOLUMES: u32 = 930;
const VOLUME: usize = 0x88;
pub(super) const LAMP: usize = 0x200;
const MOST_LAMPS: usize = 384;
const LAMP_KIND: usize = 0x18;
const SUNLIGHT: u32 = 1 << 17;
const SHADOW: usize = 0x88;
const MOST_SHADOWS: usize = 104;
const SHADOW_DEPTH: usize = 0x28;
const SHADOW_FROM: usize = 0x34;
const COPIED: u32 = 1 << 16;
const REFLECTIONS: u32 = COPIED + 0x340;
const DIFFUSE: u32 = COPIED + 0x220;
const FAR_SHADOWS: u32 = COPIED + 0xF0;
const GROUND: usize = 0x20;
const LONGEST_AXIS: f32 = 1000.0;
const FOG: u32 = COPIED + 0xD60;
const PROBES: u32 = COPIED + 0x230;
const DECALS: u32 = COPIED + 0xD0;
pub(super) const NAMES: &[u32] = &[8, BLOCK, SUN, 86, LENS, SPRITES, 168, 196, WATERLINE, 252, HAZE];
pub(super) const VIEWS: &[u32] =
    &[SHADOWS, LAMPS, DIRECTIONS, traced::DOORS, traced::LAMPS, traced::CELLS, 711, CULL, 854, VOLUMES];
pub(super) const BESIDE_THE_HEAP: &[(u32, u64)] = &[
    (SHADOWS, (MOST_SHADOWS * SHADOW) as u64),
    (LAMPS, (MOST_LAMPS * LAMP) as u64),
    (traced::DOORS, traced::whole(traced::DOORS) as u64),
    (traced::LAMPS, traced::whole(traced::LAMPS) as u64),
    (traced::CELLS, traced::whole(traced::CELLS) as u64),
];

const LIGHTS_GO_ON: &str = "COROQ_MIDDLE_IMAGE_LIGHTS";
pub(crate) const DIRECTIONS_GO_ON: &str = "COROQ_MIDDLE_IMAGE_DIRECTIONS";
pub(crate) const ZOOM_GOES_ON: &str = "COROQ_MIDDLE_IMAGE_ZOOM";
pub(crate) const WHIRLS_ON: &str = "COROQ_MIDDLE_IMAGE_WHIRLS";
pub(crate) const LEAPS_SHOWN: &str = "COROQ_MIDDLE_IMAGE_LEAPS";
pub(crate) const STARTS_SHOWN: &str = "COROQ_MIDDLE_IMAGE_STARTS";
pub(crate) const NEARS_AT_ONCE: &str = "COROQ_MIDDLE_IMAGE_NEARS";
const MARGIN: &str = "COROQ_VIEW_MARGIN";
static DIRECTIONS_TURNED: AtomicU64 = AtomicU64::new(0);
static COPIES_MOVED: AtomicU64 = AtomicU64::new(0);
static ZOOMED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MENDED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static ASTRAY: AtomicU64 = AtomicU64::new(0);

const JUMP: f64 = 10.0;
const FLICK: f64 = 0.35;
const WHIRL: f64 = 0.698;
const LED_AT_MOST: f64 = 1.57;
const LONGER: f64 = 4.0 / 3.0;
const SAME_WAY: f64 = 0.98;
const MUCH_LONGER: f64 = 2.0;
const LEAST_PART: f64 = 0.3;
const HALVINGS: usize = 12;
const A_HAIR: f64 = 1e-3;
const ZOOM: f32 = 0.1;
const LURCH: f64 = 0.5;
const SHORT_CUT: f64 = 4.0;
const BESIDE_ITS_WAY: f64 = 0.1;
const NEARS: f64 = 0.2;
const AS_LONG: u8 = 2;
const UNEVEN: f64 = 0.6;
const TWIST: f64 = 0.175;
const WALKS: f64 = 0.02;
const TURNS: f64 = 1e-3;
const SAME_PLACE: f64 = 0.05;
const SAME_TURN: f64 = 0.5;
const SAME_LENS: f64 = 1e-3;
const SAME_NUMBER: f64 = 1e-5;
const LAST_DIGITS: f32 = 1e-5;
const ALONG: f64 = 1e-4;
const ALONG_IN_STEPS: f64 = 1e-3;
const ALONG_AND_SHAKEN: f64 = 1e-2;

const VIEW: usize = 0x00;
const PROJECTION: usize = 0x40;
const AXES: usize = 0x80;
const MINUS: usize = 0xC0;
const TILE: usize = 0xD0;
const FORMER: usize = 0xE0;
const MOVED: usize = 0x110;
const FORMER_PROJECTION: usize = 0x120;
const PRODUCT: usize = 0x160;
const FORMER_PRODUCT: usize = 0x1A0;
const END: usize = 0x1E0;
const LENS_PRODUCT: usize = 0x1F0;

const ROW: usize = 16;
const CLOSE_ROW: usize = 12;

#[derive(Clone, Copy)]
enum What {
    Place,
    Minus,
    Tile,
    Right,
    Up,
    Back,
    Front,
}

const COPIES: &[(u32, usize, What, usize)] = &[
    (8, 0x00, What::Place, 3),
    (86, 0x00, What::Place, 3),
    (86, 0x10, What::Front, 3),
    (LENS, 0x00, What::Right, 3),
    (LENS, 0x10, What::Up, 3),
    (LENS, 0x20, What::Back, 3),
    (SPRITES, 0x150, What::Place, 3),
    (168, 0xD0, What::Place, 2),
    (196, 0x20, What::Minus, 3),
    (196, 0x30, What::Place, 3),
    (196, 0xF4, What::Front, 3),
    (252, 0x30, What::Place, 3),
    (711, 0x60, What::Place, 3),
    (CULL, CULL_TILE, What::Tile, 3),
    (CULL, 0xDC, What::Back, 3),
    (854, 0x60, What::Place, 3),
    (FOG, 0x000, What::Place, 3),
    (FOG, 0xB00, What::Place, 3),
    (DECALS, 0x40, What::Right, 3),
    (DECALS, 0x50, What::Up, 3),
    (DECALS, 0x60, What::Front, 3),
];

#[derive(Clone, Copy)]
enum Mended {
    Unknown,
    Another,
    Row,
    Directions,
}

fn mended(what: Mended) {
    MENDED[what as usize].fetch_add(1, Relaxed);
}

#[derive(Clone, Copy)]
enum Through {
    Scale(usize),
    Inverse(usize),
    Opening,
}

pub(super) const OF_THE_LENS: &[u32] = &[79, 80, 112, 135, 226, 230, 240, 274];
const THROUGH: &[(u32, usize, Through)] = &[
    (79, 0x30, Through::Inverse(0)),
    (79, 0x34, Through::Inverse(1)),
    (80, 0xC0, Through::Inverse(0)),
    (80, 0xC4, Through::Inverse(1)),
    (LENS, 0x0C, Through::Inverse(0)),
    (LENS, 0x1C, Through::Inverse(1)),
    (LENS, 0x80, Through::Opening),
    (LENS, 0xDC, Through::Opening),
    (112, 0x00, Through::Inverse(0)),
    (112, 0x04, Through::Inverse(1)),
    (135, 0x40, Through::Inverse(0)),
    (135, 0x44, Through::Inverse(1)),
    (SPRITES, 0x120, Through::Inverse(0)),
    (SPRITES, 0x124, Through::Inverse(1)),
    (SPRITES, 0x160, Through::Scale(0)),
    (SPRITES, 0x168, Through::Scale(1)),
    (226, 0x60, Through::Inverse(0)),
    (226, 0x64, Through::Inverse(1)),
    (230, 0x20, Through::Inverse(1)),
    (240, 0x2C, Through::Inverse(0)),
    (HAZE, 0x1C, Through::Opening),
    (HAZE, 0x90, Through::Inverse(0)),
    (HAZE, 0x94, Through::Inverse(1)),
    (274, 0x00, Through::Inverse(0)),
    (274, 0x04, Through::Inverse(1)),
    (DIRECTIONS, 0x00, Through::Inverse(0)),
    (DIRECTIONS, 0x04, Through::Inverse(1)),
];

const LOOKS: &[(u32, usize)] = &[(REFLECTIONS, 0x1B0), (DIFFUSE, 0x150), (FAR_SHADOWS, 0x00)];
const MOVES: &[(u32, usize)] = &[(REFLECTIONS, 0x1E0), (DIFFUSE, 0x180), (FAR_SHADOWS, 0x30), (DECALS, 0x30)];
const FORMERS: &[(u32, usize)] = &[(FOG, 0x650), (PROBES, 0x70)];
const HARDLY: f64 = 2e-3;

const PLANES: &[(u32, usize, bool)] = &[(196, 0x20, false), (711, 0x00, true), (854, 0x00, true)];

fn directions_go_on() -> bool {
    static TURNS: Turns = Turns::of(DIRECTIONS_GO_ON);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| middle_image::brings(DIRECTIONS_GO_ON)) && TURNS.on()
}

fn refused(switch: &str) -> bool {
    std::env::var(switch).is_ok_and(|asked| matches!(asked.trim(), "0" | "off" | "false"))
}

fn lights_go_on() -> bool {
    static TURNS: Turns = Turns::of(LIGHTS_GO_ON);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| !refused(LIGHTS_GO_ON)) && TURNS.on()
}

fn zoom_goes_on() -> bool {
    static TURNS: Turns = Turns::of(ZOOM_GOES_ON);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| !refused(ZOOM_GOES_ON)) && TURNS.on()
}

fn whirls_on() -> bool {
    static TURNS: Turns = Turns::of(WHIRLS_ON);
    static ASKED: OnceLock<bool> = OnceLock::new();
    let sorted_as_it_turns = || std::env::var(MARGIN).map_or(true, |margin| margin.trim().eq_ignore_ascii_case("auto"));
    *ASKED.get_or_init(|| !refused(WHIRLS_ON) && sorted_as_it_turns()) && TURNS.on()
}

fn leaps_are_left_out() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| !refused(LEAPS_SHOWN))
}

fn nears_as_far() -> bool {
    static TURNS: Turns = Turns::of(NEARS_AT_ONCE);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| !refused(NEARS_AT_ONCE)) && TURNS.on()
}

pub(super) fn wanted(name: u32) -> bool {
    match name {
        DIRECTIONS => directions_go_on(),
        SHADOWS | LAMPS => lights_go_on(),
        traced::DOORS | traced::LAMPS | traced::CELLS => traced::go_on(),
        _ => VIEWS.contains(&name),
    }
}

pub(super) fn sized(name: u32, block: Block) -> Block {
    let whole = BESIDE_THE_HEAP.iter().find(|(known, _)| *known == name && block.len == 0);
    whole.map_or(block, |&(_, len)| Block { len: len as u32, ..block })
}

pub(crate) fn directions_taken() -> [u64; 2] {
    [&DIRECTIONS_TURNED, &COPIES_MOVED].map(|count| count.swap(0, Relaxed))
}

pub(crate) fn mended_taken() -> [u64; 4] {
    MENDED.each_ref().map(|count| count.swap(0, Relaxed))
}

pub(crate) fn astray_taken() -> u64 {
    ASTRAY.swap(0, Relaxed)
}

pub(crate) fn zoomed_taken() -> [u64; 2] {
    ZOOMED.each_ref().map(|count| count.swap(0, Relaxed))
}

fn is_followed(len: u64) -> bool {
    let len = len.min(COPIED.into()) as u32;
    span(COPIED + len, len).is_some()
}

pub(crate) fn follows_the_copy_of(len: u64) -> bool {
    is_followed(len) && directions_go_on()
}

fn places(all: &'static [(u32, usize)], name: u32) -> impl Iterator<Item = usize> {
    all.iter().filter(move |(of, _)| *of == name).map(|&(_, at)| at)
}

fn span(name: u32, len: u32) -> Option<Range<usize>> {
    let span = match name {
        8 => 0x00..0x0C,
        BLOCK => 0x00..END,
        SUN => 0x00..0x290,
        86 => 0x00..0x1C,
        LENS => 0x00..0x230,
        79 => 0x30..0x38,
        80 => 0xC0..0xC8,
        112 | 274 => 0x00..0x08,
        135 => 0x40..0x48,
        226 => 0x60..0x68,
        230 => 0x20..0x24,
        240 => 0x2C..0x30,
        SPRITES => 0xF0..0x16C,
        168 => 0xD0..0xD8,
        196 => 0x20..0x100,
        WATERLINE => 0x00..0x40,
        252 => 0x30..0x3C,
        HAZE => 0x1C..0x98,
        DIRECTIONS => 0x00..0x34,
        711 | 854 => 0x00..0x6C,
        CULL => CULL_VIEW..CULL_END,
        VOLUMES => 0x00..len as usize / VOLUME * VOLUME,
        SHADOWS => 0x00..(len as usize / SHADOW).min(MOST_SHADOWS) * SHADOW,
        LAMPS => 0x00..(len as usize / LAMP).min(MOST_LAMPS) * LAMP,
        traced::DOORS | traced::LAMPS | traced::CELLS => 0x00..traced::whole(name),
        REFLECTIONS => 0x1B0..0x1F0,
        DIFFUSE => 0x150..0x190,
        FAR_SHADOWS => 0x00..0x80,
        FOG => 0x000..0xB0C,
        PROBES => 0x70..0xB0,
        DECALS => 0x00..0x6C,
        _ => return None,
    };
    (!span.is_empty() && span.end <= len as usize).then_some(span)
}

fn each(name: u32) -> Option<usize> {
    match name {
        SHADOWS => Some(SHADOW),
        LAMPS => Some(LAMP),
        name => traced::each(name),
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Camera {
    pub(super) moved: V,
    pub(super) ahead: f32,
    pub(super) goes: Goes,
    pub(super) shift: V,
    pub(super) blocks: FastSet<u64>,
    pub(super) minus: V,
    pub(super) tile: V,
    pub(super) former: Turn,
    pub(super) from: Turn,
    pub(super) now: Turn,
    pub(super) lurches: bool,
    pub(super) leaps: bool,
    pub(super) led: bool,
    pub(super) nears: f64,
    pub(super) along: Option<(f64, u8)>,
    pub(super) vectors_to: (Turn, V),
    pub(super) lenses: [Lens; 2],
    pub(super) grows: [f64; 2],
    pub(super) body: Option<Follow>,
    pub(super) first: Option<(Turn, Wide)>,
    pub(super) alone: Option<Turn>,
    pub(super) by_the_mouse: bool,
    pub(super) swung: Wide,
    pub(super) stands: bool,
    pub(super) short_by: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Off {
    pub(crate) metres: f64,
    pub(crate) degrees: f64,
}

struct Found {
    name: u32,
    at: u64,
    beside: u64,
    bytes: Held,
}

#[derive(Clone)]
struct Eye {
    now: Turn,
    minus: V,
    tile: V,
    former: Turn,
    moved: V,
    blocks: FastSet<u64>,
    lenses: [Lens; 2],
}

pub(super) struct Standing {
    eye: Eye,
    products: Products,
    pub(super) camera: Camera,
}

type Products = FastMap<[u8; 64], [u8; 64]>;

#[cfg(test)]
impl Standing {
    pub(super) fn for_test() -> Standing {
        let camera = Camera::default();
        let Camera { now, minus, tile, former, moved, blocks, .. } = camera.clone();
        let eye = Eye { now, minus, tile, former, moved, blocks, lenses: [lens(&[0; 64], 0); 2] };
        Standing { eye, products: Products::default(), camera }
    }
}

struct Step<'a> {
    eye: &'a Eye,
    moved: V,
    shift: V,
    now: Turn,
    zoom: [f64; 2],
    onto: Option<Spin>,
    from: Option<Spin>,
    depth: Option<(Turn, Wide)>,
    stands: bool,
    was: [V; 7],
    then: [V; 7],
    heap: Range<u64>,
}

fn float(bytes: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(from_fn(|n| bytes[at + n]))
}

fn row<const N: usize>(bytes: &[u8], at: usize) -> [f32; N] {
    from_fn(|n| float(bytes, at + 4 * n))
}

fn turned(bytes: &[u8], at: usize) -> Turn {
    from_fn(|n| row(bytes, at + 16 * n))
}

fn lens(bytes: &[u8], at: usize) -> Lens {
    let of = |cells: [usize; 2]| cells.map(|cell| f64::from(float(bytes, at + 4 * cell)));
    Lens { scale: of([0, 5]), off: of([8, 9]), depth: of([10, 14]) }
}

fn put(bytes: &mut [u8], at: usize, values: &[f32]) {
    for (n, value) in values.iter().enumerate() {
        bytes[at + 4 * n..][..4].copy_from_slice(&value.to_le_bytes());
    }
}

fn put_turn(bytes: &mut [u8], at: usize, turn: &Turn) {
    for (n, row) in turn.iter().enumerate() {
        put(bytes, at + 16 * n, row);
    }
}

fn square(bytes: &[u8], at: usize) -> [u8; 64] {
    from_fn(|n| bytes[at + n])
}

fn zoom_in(bytes: &mut [u8], projection: usize, zoom: [f64; 2]) {
    for (at, by) in [0x00, 0x14].map(|cell| projection + cell).into_iter().zip(zoom) {
        put(bytes, at, &[(f64::from(float(bytes, at)) * by) as f32]);
    }
}

impl Through {
    fn seen(self, scale: [f64; 2]) -> f64 {
        match self {
            Through::Scale(n) => scale[n],
            Through::Inverse(n) => scale[n].recip(),
            Through::Opening => 2.0 * scale[1].recip().atan().to_degrees(),
        }
    }
}

fn grown(from: [f64; 2], to: [f64; 2]) -> [f64; 2] {
    from_fn(|n| to[n] / from[n] - 1.0)
}

fn by_no_leap(by: [f64; 2]) -> [f64; 2] {
    if by.iter().all(|by| by.abs() <= 0.5 * f64::from(ZOOM)) { by } else { [0.0; 2] }
}

fn zoom_numbers(bytes: &mut [u8], name: u32, scale: [f64; 2], zoom: [f64; 2]) {
    let zoomed = from_fn(|n| zoom[n] * scale[n]);
    for &(_, at, through) in THROUGH.iter().filter(|(of, ..)| *of == name) {
        let was = through.seen(scale);
        if (f64::from(float(bytes, at)) - was).abs() <= SAME_NUMBER * was {
            put(bytes, at, &[through.seen(zoomed) as f32]);
        }
    }
}

fn multiply(bytes: &mut [u8], left: usize, right: usize, into: usize, rows: Range<usize>) {
    let right: [[f32; 4]; 4] = from_fn(|n| row(bytes, right + 16 * n));
    for n in rows {
        let left: [f32; 4] = row(bytes, left + 16 * n);
        let product: [f32; 4] = from_fn(|k| left[0] * right[0][k] + left[1] * right[1][k] + left[2] * right[2][k] + left[3] * right[3][k]);
        put(bytes, into + 16 * n, &product);
    }
}

fn product(turn: &Turn, moved: Wide, projection: &[u8]) -> [u8; 64] {
    let mut bytes = [0u8; 192];
    put_turn(&mut bytes, 0, turn);
    put(&mut bytes, 48, &narrow(moved));
    put(&mut bytes, 60, &[1.0]);
    bytes[64..128].copy_from_slice(projection);
    multiply(&mut bytes, 0, 64, 128, 0..4);
    square(&bytes, 128)
}

fn alike(a: &[u8], b: &[u8], within: f32) -> bool {
    (0..a.len()).step_by(4).all(|at| (float(a, at) - float(b, at)).abs() <= within * (1.0 + float(a, at).abs()))
}

fn close(a: V, b: V, within: f32) -> bool {
    (0..3).all(|n| (a[n] - b[n]).abs() <= within)
}

fn follows(bytes: &[u8], at: usize, row: usize, turn: &Turn, axis: usize, within: f64) -> bool {
    let seen = into_view(from_fn(|n| f64::from(float(bytes, at + row * n))), turn);
    let aside: f64 = (0..3).filter(|&n| n != axis).map(|n| seen[n].abs()).sum();
    seen[axis] > 0.0 && aside <= within * seen[axis]
}

fn rides(bytes: &[u8], at: usize, row: usize, turn: &Turn) -> bool {
    follows(bytes, at, row, turn, 0, ALONG)
}

fn looks_within(bytes: &[u8], at: usize, row: usize, turn: &Turn, within: f64) -> bool {
    (0..2).all(|axis| follows(bytes, at + 4 * axis, row, turn, axis, within))
}

fn looks(bytes: &[u8], at: usize, row: usize, turn: &Turn) -> bool {
    looks_within(bytes, at, row, turn, ALONG)
}

fn is_a_size(bytes: &[u8], at: usize) -> bool {
    let size: [f32; 4] = row(bytes, at);
    (0..2).all(|n| (size[n] * size[n + 2] - 1.0).abs() < 1e-3)
}

fn is_its_move(bytes: &[u8], at: usize, moved: V, axes: &Turn) -> bool {
    let before = at - 3 * ROW;
    let told = || looks(bytes, before, ROW, axes) || (0..2).all(|n| is_a_size(bytes, before + ROW * n));
    close(row(bytes, at), moved, 1e-3) && (turn::length(wide(moved)) > HARDLY || told())
}

fn carried_by(bytes: &[u8], at: usize, moved: Wide) -> [f64; 4] {
    from_fn(|k| (0..3).map(|n| moved[n] * f64::from(float(bytes, at + ROW * n + 4 * k))).sum())
}

fn leads_back(bytes: &[u8], at: usize, former: &Turn, moved: Wide) -> bool {
    let (by, last) = (carried_by(bytes, at, moved), row::<4>(bytes, at + 3 * ROW));
    let carried = |k: usize| (f64::from(last[k]) - by[k]).abs() <= 1e-4 * (1.0 + by[k].abs());
    rides(bytes, at, ROW, former) && [0, 1, 3].into_iter().all(carried)
}

fn lead_back(bytes: &mut [u8], at: usize, moved: [Wide; 2], spin: Option<&Spin>) {
    let was = carried_by(bytes, at, moved[0]);
    if let Some(spin) = spin {
        lean(bytes, at, ROW, 4, spin);
    }
    let (now, last) = (carried_by(bytes, at, moved[1]), row::<4>(bytes, at + 3 * ROW));
    put(bytes, at + 3 * ROW, &from_fn::<_, 4, _>(|k| (f64::from(last[k]) - was[k] + now[k]) as f32));
}

fn lean(bytes: &mut [u8], at: usize, row: usize, columns: usize, spin: &Spin) {
    for k in 0..columns {
        let was = from_fn(|n| f64::from(float(bytes, at + row * n + 4 * k)));
        for (n, x) in spun(spin, was).into_iter().enumerate() {
            put(bytes, at + row * n + 4 * k, &[x as f32]);
        }
    }
}

fn culls_from(cull: &[u8], turn: &Turn, tile: V) -> bool {
    turned(cull, CULL_VIEW) == *turn && row::<3>(cull, CULL_PLACE) == [0.0; 3] && row::<3>(cull, CULL_TILE) == tile
}

fn lens_before(bytes: &[u8], now: &Turn, former: &Turn, moved: Wide, scale: [f64; 2]) -> Option<Vec<u8>> {
    let through = &bytes[0x4C..0x8C];
    let mut before = through.to_vec();
    let [across, down] = scale.map(|scale| [scale as f32]);
    put(&mut before, 0x00, &across);
    put(&mut before, 0x14, &down);
    let was = product(former, moved, &before);
    let leads_there = alike(&was, &bytes[0x8C..0xCC], 1e-4) && !alike(&was, &product(now, [0.0; 3], through), 1e-4);
    leads_there.then_some(before)
}

fn swap(bytes: &mut [u8], at: usize, products: &Products, turn: &Turn, spin: Option<&Spin>) {
    if let Some(now) = products.get(&square(bytes, at)) {
        bytes[at..at + 64].copy_from_slice(now);
    } else if let Some(spin) = spin.filter(|_| rides(bytes, at, ROW, turn)) {
        lean(bytes, at, ROW, 4, spin);
    }
}

fn turn_the_product(bytes: &mut [u8], at: usize, products: &Products, turn: &Turn, spin: Option<&Spin>) {
    let Some(onto) = spin.filter(|_| follows(bytes, at, ROW, turn, 0, ALONG_AND_SHAKEN)) else {
        return swap(bytes, at, products, turn, spin);
    };
    let was = square(bytes, at);
    let mut leaned = was;
    lean(&mut leaned, 0, ROW, 4, onto);
    let now = match products.get(&was) {
        Some(now) if alike(now, &leaned, 1e-4) => *now,
        known => {
            mended(if known.is_some() { Mended::Another } else { Mended::Unknown });
            leaned
        }
    };
    bytes[at..at + 64].copy_from_slice(&now);
}

fn push(out: &mut Vec<Patch>, at: u64, was: &[u8], now: &[u8]) {
    let changed = |n: &usize| was[4 * n..4 * n + 4] != now[4 * n..4 * n + 4];
    let Some(first) = (0..was.len() / 4).find(changed) else { return };
    let last = (first..was.len() / 4).rfind(changed).unwrap_or(first);
    let part = 4 * first..4 * last + 4;
    out.push(Patch { at: at + part.start as u64, was: (&was[part.clone()]).into(), now: (&now[part]).into() });
}

fn given<'a>(image: &'a Image<'_>, seen: &'a Seen) -> impl Iterator<Item = Given> + 'a {
    let named = |block: &Block| if block.len as usize == END { BLOCK } else { COPIED + block.len.min(COPIED) };
    let direct = image.blocks.iter().map(move |&block| (named(&block), block, block.at));
    seen.constants.iter().chain(&seen.views).copied().chain(direct)
}

fn read(image: &Image<'_>, given: impl Iterator<Item = Given>) -> Result<Vec<Found>, Why> {
    let mut once = FastSet::default();
    let given = given.filter(|&(name, block, _)| once.insert((name, block.at)));
    let given: Vec<(Given, Range<usize>)> = given.filter_map(|given| Some((given, span(given.0, given.1.len)?))).collect();
    let parts: Vec<(u64, usize)> = given.iter().map(|((_, block, _), span)| (block.at + span.start as u64, span.len())).collect();
    let (all, lent, mut from) = (image.bytes(&parts).ok_or(Why::Unread)?, nothing_twice(), 0);
    let take = |((name, block, beside), span): (Given, Range<usize>)| {
        let part = from..from + span.len();
        from = part.end;
        let bytes = if lent && span.start == 0 {
            Held::Lent(all.clone(), part)
        } else {
            let mut bytes = vec![0; span.end];
            bytes[span].copy_from_slice(&all[part]);
            Held::Own(bytes)
        };
        Found { name, at: block.at, beside, bytes }
    };
    Ok(given.into_iter().map(take).filter(|block| !is_the_air(block)).collect())
}

fn is_the_air(block: &Found) -> bool {
    block.name == FAR_SHADOWS && float(&block.bytes, GROUND) > LONGEST_AXIS
}

fn most<'a, K: std::hash::Hash + Eq>(blocks: impl Iterator<Item = &'a Found>, key: impl Fn(&[u8]) -> K) -> Option<Vec<&'a Found>> {
    let mut groups: FastMap<K, Vec<&Found>> = FastMap::default();
    for block in blocks {
        groups.entry(key(&block.bytes)).or_default().push(block);
    }
    groups.into_values().max_by_key(|group| (group.len(), group.iter().map(|block| Reverse(block.at)).max()))
}

fn sees(block: &Found) -> bool {
    block.name == BLOCK && float(&block.bytes, PROJECTION + 0x2C) == -1.0 && float(&block.bytes, PROJECTION + 0x3C) == 0.0
}

fn whole(block: &Found) -> bool {
    let mut made = block.bytes.to_vec();
    multiply(&mut made, VIEW, PROJECTION, PRODUCT, 0..4);
    multiply(&mut made, FORMER, FORMER_PROJECTION, FORMER_PRODUCT, 0..4);
    alike(&made[PRODUCT..], &block.bytes[PRODUCT..], 1e-5)
}

impl Eye {
    fn main<'a>(cameras: impl Iterator<Item = &'a Found>) -> Result<Self, Why> {
        let main = most(cameras, |bytes| -> [u8; 60] { from_fn(|n| bytes[if n < 48 { VIEW + n } else { MINUS + n - 48 }]) });
        let main = main.ok_or(Why::NoCamera)?;
        let usual = most(main.iter().copied(), |bytes| square(bytes, FORMER)).ok_or(Why::NoCamera)?;
        let bytes = &usual[0].bytes;
        let through = most(usual.iter().copied(), |bytes| square(bytes, PROJECTION)).map_or(bytes, |all| &all[0].bytes);
        let eye = Eye {
            now: turned(bytes, VIEW),
            minus: row(bytes, MINUS),
            tile: row(bytes, TILE),
            former: turned(bytes, FORMER),
            moved: row(bytes, MOVED),
            blocks: main.iter().map(|block| block.at).collect(),
            lenses: [PROJECTION, FORMER_PROJECTION].map(|at| lens(through, at)),
        };
        let sound = turn::sound(&eye.now) && turn::sound(&eye.former) && main.iter().all(|block| whole(block));
        if sound { Ok(eye) } else { Err(Why::NoCamera) }
    }

    fn owns(&self, block: &Found) -> bool {
        block.name == BLOCK && self.blocks.contains(&block.at)
    }

    fn camera(&self) -> Camera {
        let moved = narrow(into_world(wide(self.moved), &self.former));
        Camera {
            moved,
            ahead: 0.0,
            goes: Goes::AsItWent,
            shift: [0.0; 3],
            blocks: self.blocks.clone(),
            minus: self.minus,
            tile: self.tile,
            former: self.former,
            from: self.now,
            now: self.now,
            lurches: false,
            leaps: false,
            led: false,
            nears: 0.0,
            along: None,
            vectors_to: (self.former, moved),
            lenses: self.lenses,
            grows: [0.0; 2],
            body: None,
            first: None,
            alone: None,
            by_the_mouse: false,
            swung: [0.0; 3],
            stands: false,
            short_by: 0.0,
        }
    }

    fn cut(&self, found: &[Found], camera: &Camera) -> bool {
        let (jump, flick) = (turn::length(wide(camera.moved)), turn::angle(&camera.former, &self.now));
        let zoomed = |block: &Found| {
            let scale = |at: usize| float(&block.bytes, PROJECTION + at) / float(&block.bytes, FORMER_PROJECTION + at);
            (scale(0x00) - 1.0).abs() > ZOOM || (scale(0x14) - 1.0).abs() > ZOOM
        };
        !jump.is_finite() || jump > JUMP || flick > WHIRL || found.iter().any(|block| self.owns(block) && zoomed(block))
    }

    fn values(turn: &Turn, minus: V, tile: V) -> [V; 7] {
        let back = column(turn, 2);
        [minus.map(|x| -x), minus, tile, column(turn, 0), column(turn, 1), back, back.map(|x| -x)]
    }
}

impl<'a> Step<'a> {
    fn new(eye: &'a Eye, camera: &Camera, heap: &Range<u64>) -> Self {
        let (now, shift, zoom) = (camera.now, camera.shift, camera.zoom());
        let minus = from_fn(|n| eye.minus[n] - shift[n]);
        let tile = from_fn(|n| eye.tile[n] + shift[n]);
        let spin = |zoom: [f64; 2]| camera.looks_elsewhere().then(|| turn::spin_and_zoom(&eye.now, &now, zoom));
        let moved = eye.camera().moved;
        let depth = match camera.stands {
            false => Some(camera.first.unwrap_or((eye.now, [0.0; 3]))),
            true => (shift != [0.0; 3]).then(|| (eye.former, wide(moved).map(|n| -n))),
        };
        Step {
            eye,
            moved,
            shift,
            now,
            zoom,
            onto: spin(zoom),
            from: spin(zoom.map(f64::recip)),
            depth,
            stands: camera.stands,
            was: Eye::values(&eye.now, eye.minus, eye.tile),
            then: Eye::values(&now, minus, tile),
            heap: heap.clone(),
        }
    }

    fn crossed(&self) -> Option<[isize; 2]> {
        let [from, to] = [&self.was, &self.then].map(|values| values[What::Place as usize]);
        traced::crossed(from, to)
    }

    fn camera(&self, bytes: &mut [u8]) {
        if self.onto.is_some() {
            put_turn(bytes, VIEW, &self.now);
            put_turn(bytes, AXES, &from_fn(|n| column(&self.now, n)));
            zoom_in(bytes, PROJECTION, self.zoom);
            multiply(bytes, VIEW, PROJECTION, PRODUCT, 0..4);
        }
        put(bytes, MINUS, &self.then[What::Minus as usize]);
        put(bytes, TILE, &self.then[What::Tile as usize]);
        let along = into_view(wide(self.shift), &turned(bytes, FORMER));
        let moved: V = row(bytes, MOVED);
        put(bytes, MOVED, &from_fn::<_, 3, _>(|n| (f64::from(moved[n]) + along[n]) as f32));
        multiply(bytes, FORMER, FORMER_PROJECTION, FORMER_PRODUCT, 3..4);
    }

    fn sun(&self, bytes: &mut [u8]) {
        let shift = wide(self.shift);
        let along = into_view(shift, &turned(bytes, 0x00));
        for cascade in 0..4 {
            let (scale, offset): (V, V) = (row(bytes, 0x90 + 16 * cascade), row(bytes, 0xD0 + 16 * cascade));
            put(bytes, 0xD0 + 16 * cascade, &from_fn::<_, 3, _>(|n| (f64::from(offset[n]) + f64::from(scale[n]) * along[n]) as f32));
        }
        for at in [0x210, 0x220, 0x230] {
            let along = dot(wide(row(bytes, at)), shift);
            put(bytes, at + 12, &[(f64::from(float(bytes, at + 12)) + along) as f32]);
        }
        if let Some(onto) = &self.onto {
            lean(bytes, 0x250, ROW, 4, onto);
        }
    }

    fn planes(&self, bytes: &mut [u8], at: usize, world: bool) {
        let place = wide(self.was[What::Place as usize]);
        let then: Wide = from_fn(|n| place[n] + f64::from(self.shift[n]));
        let as_long = |was: Wide, now: Wide| {
            let by = if self.zoom == [1.0; 2] { 1.0 } else { turn::length(was) / turn::length(now) };
            now.map(|n| by * n)
        };
        for at in (at..at + 0x60).step_by(16) {
            let was = wide(row(bytes, at));
            let now = self.onto.as_ref().map_or(was, |onto| as_long(was, spun(onto, was)));
            put(bytes, at, &narrow(now));
            if world {
                put(bytes, at + 12, &[(f64::from(float(bytes, at + 12)) + dot(was, place) - dot(now, then)) as f32]);
            }
        }
    }

    fn volumes(&self, bytes: &mut [u8]) {
        let (front, then) = (wide(self.was[What::Front as usize]), wide(self.then[What::Front as usize]));
        for volume in bytes.chunks_exact_mut(VOLUME) {
            let (place, [near, far]): (V, [f32; 2]) = (row(volume, 0x00), row(volume, 0x80));
            let deep = dot(wide(place), front);
            let ours = (0.5 * (f64::from(near) + f64::from(far)) - deep).abs() <= 1e-3 * (1.0 + deep.abs());
            if !ours {
                continue;
            }
            let now: V = from_fn(|n| place[n] - self.shift[n]);
            let framed = (0..3).all(|n| float(volume, 0x3C + 16 * n) == place[n]);
            put(volume, 0x00, &now);
            for (n, x) in now.into_iter().enumerate().filter(|_| framed) {
                put(volume, 0x3C + 16 * n, &[x]);
            }
            let deeper = dot(wide(now), then) - deep;
            for at in [0x80, 0x84] {
                put(volume, at, &[(f64::from(float(volume, at)) + deeper) as f32]);
            }
        }
    }

    fn lamp(&self, lamp: &[u8]) -> Option<V> {
        let kind = u32::from_le_bytes(from_fn(|n| lamp[LAMP_KIND + n]));
        let place: V = row(lamp, 0x00);
        (kind != 0 && kind & SUNLIGHT == 0).then(|| from_fn(|n| place[n] - self.shift[n]))
    }

    fn shadow(&self, shadow: &[u8]) -> Option<V> {
        let (depth, from): (V, V) = (row(shadow, SHADOW_DEPTH), row(shadow, SHADOW_FROM));
        (depth != [0.0; 3]).then(|| from_fn(|n| from[n] + self.shift[n]))
    }

    fn places(&self, name: u32, bytes: &[u8], mut goes: impl FnMut(usize, V)) {
        let Some(each) = each(name).filter(|_| name != traced::CELLS) else { return };
        let mut moved = 0;
        for (n, one) in bytes.chunks_exact(each).enumerate() {
            let (at, place) = match name {
                SHADOWS => (SHADOW_FROM, self.shadow(one)),
                LAMPS => (0x00, self.lamp(one)),
                _ => (0x00, traced::stays_in_the_world(name, one, self.shift)),
            };
            place.into_iter().for_each(|place| goes(n * each + at, place));
            moved += u64::from(place.is_some());
        }
        traced::count(if matches!(name, traced::DOORS | traced::LAMPS) { moved } else { 0 });
    }

    fn places_alone(&self, block: &Found, out: &mut Vec<Patch>) {
        self.places(block.name, &block.bytes, |at, place| {
            let mut now = [0; 12];
            put(&mut now, 0, &place);
            push(out, block.at + at as u64, &block.bytes[at..at + now.len()], &now);
        });
    }

    fn cull(&self, block: &Found, now: &mut [u8], products: &Products) {
        let (was, eye, aside) = (&block.bytes[..], self.eye, wide(self.shift));
        put_turn(now, CULL_VIEW, &self.now);
        zoom_in(now, CULL_LENS, self.zoom);
        let by_its_records = self.heap.contains(&block.at) && culls_from(was, &eye.now, eye.tile);
        let away = into_view(aside.map(|n| -n), &self.now);
        if by_its_records && self.shift != [0.0; 3] {
            let from: V = row(was, CULL_EYE);
            put(now, CULL_PLACE, &narrow(away));
            put(now, CULL_TILE, &eye.tile);
            put(now, CULL_EYE, &from_fn::<_, 3, _>(|n| from[n] + self.shift[n]));
        }
        if let Some(before) = lens_before(was, &eye.now, &eye.former, wide(eye.moved), eye.lenses[1].scale) {
            if let Some((depth, from)) = &self.depth {
                let back = into_view(from_fn(|n| if by_its_records { -from[n] } else { aside[n] - from[n] }), depth);
                let lens = if self.stands { &before } else { &was[CULL_LENS..CULL_PRODUCT] };
                now[CULL_PRODUCT..CULL_TILE].copy_from_slice(&product(depth, back, lens));
            }
        } else if by_its_records && (self.onto.is_some() || self.shift != [0.0; 3]) {
            let through = product(&self.now, away, &now[CULL_LENS..CULL_PRODUCT]);
            now[CULL_PRODUCT..CULL_TILE].copy_from_slice(&through);
        } else {
            swap(now, CULL_PRODUCT, products, &eye.now, self.onto.as_ref());
        }
    }

    fn other(&self, block: &Found, products: &Products) -> Vec<u8> {
        let (was, mut now) = (&block.bytes[..], block.bytes.to_vec());
        let holds = |at: usize, what: What, n: usize| (0..n).all(|k| float(was, at + 4 * k) == self.was[what as usize][k]);
        for &(_, at, world) in PLANES.iter().filter(|(name, ..)| *name == block.name) {
            if close(row(was, at + 0x40), self.was[What::Front as usize], 1e-6) {
                self.planes(&mut now, at, world);
            }
        }
        for &(_, at, what, n) in COPIES.iter().filter(|(name, ..)| *name == block.name) {
            let held = holds(at, what, n);
            if held || block.name == LENS && close(row(was, at), self.was[what as usize], LAST_DIGITS) {
                put(&mut now, at, &self.then[what as usize][..n]);
                if !held {
                    mended(Mended::Row);
                }
            }
        }
        let (onto, from) = (self.onto.as_ref(), self.from.as_ref());
        match block.name {
            SUN if self.eye.blocks.contains(&block.beside) || rides(was, 0x250, ROW, &self.eye.now) => self.sun(&mut now),
            VOLUMES => self.volumes(&mut now),
            SHADOWS | LAMPS | traced::DOORS | traced::LAMPS => self.places(block.name, was, |at, place| put(&mut now, at, &place)),
            traced::CELLS => traced::cells(&mut now, self.crossed().unwrap_or_default()),
            LENS => {
                let turns = if self.stands_as_the_camera(was) { turn_the_product } else { swap };
                turns(&mut now, LENS_PRODUCT, products, &self.eye.now, onto);
            }
            HAZE if close(row(was, 0x40), self.moved, 1e-3) => {
                let moved: V = row(was, 0x40);
                put(&mut now, 0x40, &from_fn::<_, 3, _>(|n| moved[n] + self.shift[n]));
            }
            CULL if turned(was, CULL_VIEW) == self.eye.now => self.cull(block, &mut now, products),
            SPRITES | WATERLINE => {
                let at = if block.name == SPRITES { 0xF0 } else { 0x00 };
                if let Some(from) = from.filter(|_| rides(was, at, ROW, &self.eye.now)) {
                    lean(&mut now, at, ROW, 3, from);
                }
            }
            DIRECTIONS => {
                if let Some(from) = from.filter(|_| looks_within(was, 0x10, CLOSE_ROW, &self.eye.now, ALONG_IN_STEPS)) {
                    lean(&mut now, 0x10, CLOSE_ROW, 3, from);
                    DIRECTIONS_TURNED.fetch_add(1, Relaxed);
                    if !looks(was, 0x10, CLOSE_ROW, &self.eye.now) {
                        mended(Mended::Directions);
                    }
                }
            }
            copied if copied > COPIED => {
                self.copied(copied, was, &mut now, products);
                COPIES_MOVED.fetch_add(u64::from(was != now), Relaxed);
            }
            _ => {}
        }
        if self.zoom != [1.0; 2] && self.is_seen_through_its_lens(block) {
            zoom_numbers(&mut now, block.name, self.eye.lenses[0].scale, self.zoom);
        }
        now
    }

    fn stands_as_the_camera(&self, lens: &[u8]) -> bool {
        let rows = [(0x00, What::Right), (0x10, What::Up), (0x20, What::Back)];
        rows.into_iter().all(|(at, what)| close(row(lens, at), self.was[what as usize], LAST_DIGITS))
    }

    fn looks_another_way(&self, was: &[u8], now: &[u8]) -> bool {
        let has_one = now[LENS_PRODUCT..].iter().any(|&byte| byte != 0);
        has_one && self.stands_as_the_camera(was) && !follows(now, LENS_PRODUCT, ROW, &self.now, 0, ALONG_AND_SHAKEN)
    }

    fn is_seen_through_its_lens(&self, block: &Found) -> bool {
        match block.name {
            DIRECTIONS => looks_within(&block.bytes, 0x10, CLOSE_ROW, &self.eye.now, ALONG_IN_STEPS),
            _ => block.beside == 0 || self.eye.blocks.contains(&block.beside),
        }
    }

    fn copied(&self, name: u32, was: &[u8], now: &mut [u8], products: &Products) {
        let (shift, moved) = (wide(self.shift), wide(self.moved));
        for at in places(LOOKS, name) {
            if let Some(from) = self.from.as_ref().filter(|_| looks(was, at, ROW, &self.eye.now)) {
                lean(now, at, ROW, 4, from);
            }
        }
        for at in places(MOVES, name).filter(|&at| is_its_move(was, at, self.moved, &self.eye.now)) {
            let moved: V = row(was, at);
            put(now, at, &from_fn::<_, 3, _>(|n| moved[n] + self.shift[n]));
        }
        for at in places(FORMERS, name).filter(|&at| leads_back(was, at, &self.eye.former, moved)) {
            lead_back(now, at, [moved, from_fn(|n| moved[n] + shift[n])], None);
        }
        if name == FAR_SHADOWS {
            let turns = if looks(was, 0x00, ROW, &self.eye.now) { turn_the_product } else { swap };
            turns(now, 0x40, products, &self.eye.now, self.onto.as_ref());
        }
    }
}

pub(super) fn patches(
    image: &Image<'_>, seen: &Seen, ahead: f32, real: Option<&Camera>, slows: Option<&mut Slows>, next: Option<&Next>, out: &mut Vec<Patch>,
) -> Result<Camera, Why> {
    let found = read(image, given(image, seen).filter(|(name, ..)| *name != traced::CELLS && !OF_THE_LENS.contains(name)))?;
    let eye = Eye::main(found.iter().filter(|block| sees(block)))?;
    let mut camera = eye.camera();
    if let Some(real) = real {
        if real.from != camera.from || real.minus != camera.minus {
            return Err(Why::NoCamera);
        }
        (camera.moved, camera.former, camera.lurches, camera.along) = (real.moved, real.former, real.lurches, real.along);
    }
    if eye.cut(&found, &camera) {
        return Err(Why::Cut);
    }
    let part = slows.map_or(1.0, |slows| slows.part(&camera.former, &camera.from));
    let before = real.map_or(camera.lenses[1], |real| real.lenses[1]).scale;
    camera.lurches |= turn::angle(&camera.former, &camera.from) > FLICK;
    camera.led = next.is_some_and(|next| camera.is_led_to(next));
    camera.leaps = leaps_are_left_out() && !camera.led && next.is_some_and(|next| camera.leaps_to(next));
    if let Some((goes, part, (shift, now, nears))) = next.and_then(|next| camera.way_to(next)) {
        (camera.ahead, camera.goes, camera.shift, camera.now, camera.nears) = (ahead * (2.0 * part) as f32, goes, shift, now, nears);
        next.into_iter().for_each(|next| camera.leaves_from(next.by_hand.drawn, next.by_hand.arm));
        next.into_iter().for_each(|next| camera.turns_by_hand(next.by_hand.at(part), next.by_hand.arm));
        next.into_iter().for_each(|next| camera.stops_where_the_title_looked(&next.by_hand));
        next.into_iter().filter(|next| next.by_hand.stays).for_each(|_| camera.stays_where_it_was_seen());
    } else if part == 0.0 && !camera.lurches {
        return Err(Why::Stops);
    } else {
        let ahead = ahead * part;
        (camera.ahead, camera.goes) = (ahead, if part < 1.0 { Goes::LessFar } else { Goes::AsItWent });
        let stays = next.is_some_and(|next| next.by_hand.stays);
        camera.shift = if stays { [0.0; 3] } else { camera.moved.map(|x| x * ahead) };
        camera.now = turn::carried(&camera.former, &camera.from, ahead);
    }
    if zoom_goes_on() && !matches!(camera.goes, Goes::ShortOfTheNext { .. }) {
        let to_the_next = next.filter(|_| camera.goes == Goes::ToTheNext).and_then(|next| camera.grows_half_way_to(next));
        camera.grows = to_the_next.unwrap_or_else(|| camera.grows_as_it_went(before));
        ZOOMED[usize::from(to_the_next.is_none())].fetch_add(u64::from(camera.grows != [0.0; 2]), Relaxed);
    }
    lays(image, seen, &found, &eye, &mut Products::default(), camera, out)
}

pub(super) fn stands(
    image: &Image<'_>, seen: &Seen, known: Option<Standing>, real: Option<&Camera>, next: &Next, out: &mut Vec<Patch>,
) -> Result<Standing, Why> {
    let found = read(image, given(image, seen).filter(|(name, ..)| *name != traced::CELLS && !OF_THE_LENS.contains(name)))?;
    let known_as = known.as_ref().map(|known| (known.eye.now, known.eye.minus)).or(real.map(|real| (real.from, real.minus)));
    let same = |block: &Found| known_as.is_none_or(|known| (turned(&block.bytes, VIEW), row(&block.bytes, MINUS)) == known);
    let mut eye = match (Eye::main(found.iter().filter(|block| sees(block) && same(block))), &known) {
        (Ok(eye), _) => eye,
        (Err(_), Some(known)) => known.eye.clone(),
        (Err(why), None) => return Err(why),
    };
    let mut camera = eye.camera();
    if let Some(real) = real {
        (camera.moved, camera.former, camera.along) = (real.moved, real.former, real.along);
    }
    if known.is_none() && eye.cut(&found, &camera) {
        return Err(Why::Cut);
    }
    if let Some(known) = &known {
        let Camera { now, alone, shift, swung, nears, short_by, .. } = known.camera;
        (camera.now, camera.alone, camera.shift, camera.swung) = (now, alone, shift, swung);
        (camera.nears, camera.short_by) = (nears, short_by);
    } else {
        (_, _, (camera.shift, camera.now, camera.nears)) = camera.way_to(next).ok_or(Why::Cut)?;
        camera.turns_by_hand(next.by_hand.half_way, next.by_hand.arm);
        camera.stops_where_the_title_looked(&next.by_hand);
    }
    (camera.goes, camera.stands) = (Goes::ToTheNext, true);
    let mut products = Products::default();
    if let Some(known) = known {
        eye.blocks.extend(&known.eye.blocks);
        camera.blocks.extend(&known.eye.blocks);
        products = known.products;
    }
    let camera = lays(image, seen, &found, &eye, &mut products, camera, out)?;
    Ok(Standing { eye, products, camera })
}

fn lays(
    image: &Image<'_>, seen: &Seen, found: &[Found], eye: &Eye, products: &mut Products, camera: Camera, out: &mut Vec<Patch>,
) -> Result<Camera, Why> {
    let step = Step::new(eye, &camera, &seen.heap);
    if camera.shift == [0.0; 3] && !camera.looks_elsewhere() {
        for block in found.iter().filter(|block| block.name == CULL) {
            push(out, block.at, &block.bytes, &step.other(block, products));
        }
        return Ok(camera);
    }
    let mut cameras = Vec::new();
    for block in found.iter().filter(|block| eye.owns(block)) {
        let mut now = block.bytes.to_vec();
        step.camera(&mut now);
        push(out, block.at, &block.bytes, &now);
        cameras.push((&block.bytes, now));
    }
    for at in [FORMER_PRODUCT, PRODUCT] {
        products.extend(cameras.iter().map(|(was, now)| (square(was, at), square(now, at))));
    }
    let with = |names: &'static [u32]| read(image, given(image, seen).filter(|(name, ..)| names.contains(name)));
    let cells = if step.crossed().is_some() { with(&[traced::CELLS])? } else { Vec::new() };
    let lenses = if step.zoom != [1.0; 2] { with(OF_THE_LENS)? } else { Vec::new() };
    let alone = nothing_twice();
    for block in found.iter().chain(&cells).chain(&lenses).filter(|block| block.name != BLOCK) {
        if alone && matches!(block.name, SHADOWS | LAMPS | traced::DOORS | traced::LAMPS) {
            step.places_alone(block, out);
            continue;
        }
        let now = step.other(block, products);
        if block.name == LENS && step.looks_another_way(&block.bytes, &now) {
            ASTRAY.fetch_add(1, Relaxed);
        }
        let each = each(block.name).unwrap_or(block.bytes.len());
        for (n, (was, now)) in block.bytes.chunks(each).zip(now.chunks(each)).enumerate() {
            push(out, block.at + (n * each) as u64, was, now);
        }
    }
    Ok(camera)
}

pub(super) fn looks_to(turn: &Turn) -> Wide {
    into_world([0.0, 0.0, -1.0], turn)
}

fn along(step: Wide, from: &Turn, to: &Turn) -> f64 {
    let (from, to) = (looks_to(from), looks_to(to));
    let way: Wide = from_fn(|n| from[n] + to[n]);
    (0..3).map(|n| step[n] * way[n]).sum::<f64>() / turn::length(way).max(f64::MIN_POSITIVE)
}

fn nearer(steady: f64, now: f64) -> f64 {
    Some(now - steady).filter(|&nearer| nearer > NEARS + UNEVEN * steady.abs()).unwrap_or(0.0)
}

impl Next {
    fn step(&self) -> Wide {
        from_fn(|n| f64::from(self.next.place[n]) - f64::from(self.drawn.place[n]))
    }
}

impl Camera {
    fn zoom(&self) -> [f64; 2] {
        self.grows.map(|by| 1.0 + by)
    }

    pub(super) fn culls_with(&self, cull: &[u8]) -> bool {
        culls_from(cull, &self.from, self.tile)
    }

    fn looks_elsewhere(&self) -> bool {
        self.now != self.from || self.grows != [0.0; 2]
    }

    fn grows_half_way_to(&self, next: &Next) -> Option<[f64; 2]> {
        let [drawn, next] = next.scales?;
        let is_drawn = grown(self.lenses[0].scale, drawn).iter().all(|off| off.abs() <= SAME_LENS);
        is_drawn.then(|| by_no_leap(grown(drawn, next).map(|by| 0.5 * by)))
    }

    fn grows_as_it_went(&self, before: [f64; 2]) -> [f64; 2] {
        by_no_leap(grown(self.lenses[0].scale, before).map(|by| -by * f64::from(self.ahead)))
    }

    fn may_go_on_by(&self, step: Wide) -> bool {
        let apart = from_fn(|n| step[n] - f64::from(self.moved[n]));
        turn::length(apart) <= LURCH + UNEVEN * turn::length(wide(self.moved))
    }

    fn goes_on_from(&self, last: &Camera) -> bool {
        let step = |camera: &Camera| turn::spin(&camera.former, &camera.from).map(narrow);
        last.may_go_on_by(wide(self.moved)) && turn::angle(&step(last), &step(self)) <= TWIST
    }

    pub(super) fn only_guesses(&self) -> bool {
        (self.lurches || self.leaps) && self.goes.towards_the_next().is_none()
    }

    pub(super) fn off(&self, last: &Camera) -> Option<[Off; 2]> {
        let moves = turn::length(wide(self.moved)) > WALKS || turn::angle(&self.former, &self.from) > TURNS;
        let middle = turn::carried(&self.former, &self.from, -0.5);
        let from_the_middle = |shift: Wide, turn: &Turn| Off {
            metres: turn::length(from_fn(|n| shift[n] - 0.5 * f64::from(self.moved[n]))),
            degrees: turn::angle(turn, &middle).to_degrees(),
        };
        let by_half = || from_the_middle(wide(last.moved).map(|n| 0.5 * n), &turn::carried(&last.former, &last.from, 0.5));
        (moves && !self.lurches).then(|| [from_the_middle(wide(last.shift), &last.now), by_half()])
    }

    pub(super) fn apart(&self, Stance { turn, place }: &Stance) -> Off {
        Off {
            metres: turn::length(from_fn(|n| f64::from(place[n]) + f64::from(self.minus[n]))),
            degrees: turn::angle(&self.from, turn).to_degrees(),
        }
    }

    fn is_where(&self, next: &Next) -> bool {
        let off = self.apart(&next.drawn);
        off.metres <= SAME_PLACE && off.degrees <= SAME_TURN
    }

    fn is_followed_by(&self, next: &Next) -> bool {
        let step = next.step();
        let slows = turn::length(step) <= turn::length(wide(self.moved));
        let goes_on = slows && !self.lurches || self.may_go_on_by(step) || next.by_hand.stays;
        self.is_where(next) && turn::length(step) <= JUMP && goes_on
    }

    fn leaps_to(&self, next: &Next) -> bool {
        let step = next.step();
        let apart = turn::length(from_fn(|n| step[n] - f64::from(self.moved[n])));
        let is_near = apart <= SHORT_CUT && turn::length(step) <= JUMP;
        self.is_where(next) && is_near && !self.is_followed_by(next) && self.goes_beside_the_way_of(step) > BESIDE_ITS_WAY
    }

    fn goes_beside_the_way_of(&self, step: Wide) -> f64 {
        let half = wide(self.moved).map(|n| 0.5 * n);
        let along = |of: Wide| (0..3).map(|n| of[n] * step[n]).sum::<f64>();
        let part = (along(half) / along(step).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
        turn::length(from_fn(|n| half[n] - part * step[n]))
    }

    pub(super) fn as_the_title_left_it(&self) -> Camera {
        Camera {
            ahead: 0.0,
            goes: Goes::AsItWent,
            shift: [0.0; 3],
            now: self.from,
            leaps: false,
            led: false,
            nears: 0.0,
            grows: [0.0; 2],
            body: None,
            first: None,
            alone: None,
            by_the_mouse: false,
            swung: [0.0; 3],
            stands: true,
            short_by: 0.0,
            ..self.clone()
        }
    }

    fn goes_towards(&self, next: &Next) -> Option<Goes> {
        let turned_on = || self.is_turned_on_to(&next.next.turn).then_some(Goes::ToTheNext);
        self.is_followed_by(next).then(|| turned_on().or_else(|| self.as_far_as_sorted(next))).flatten()
    }

    fn is_led_to(&self, next: &Next) -> bool {
        next.by_hand.led
            && next.by_hand.looked.is_some()
            && self.is_where(next)
            && turn::length(next.step()) <= JUMP
            && turn::angle(&self.from, &next.next.turn) <= LED_AT_MOST
            && self.goes_towards(next).is_none()
    }

    fn way_to(&self, next: &Next) -> Option<(Goes, f64, (V, Turn, f64))> {
        let goes = self.goes_towards(next).or_else(|| self.is_led_to(next).then_some(Goes::ToTheNext))?;
        let part = goes.towards_the_next()?;
        let (step, now, nears) = (next.step(), self.turned_to(next, part), (1.0 - part) * self.nears_at_once(next));
        let ahead = looks_to(&now);
        Some((goes, part, (narrow(from_fn(|n| part * step[n] + nears * ahead[n])), now, nears)))
    }

    fn went_along(&self) -> f64 {
        along(wide(self.moved), &self.former, &self.from)
    }

    fn goes_along_after(&mut self, last: &Camera) {
        let (own, (steady, long)) = (self.went_along(), last.along.unwrap_or_else(|| (last.went_along(), 0)));
        self.along = Some(if long < AS_LONG && nearer(steady, own) > 0.0 { (steady, long + 1) } else { (own, 0) });
    }

    fn nears_at_once(&self, next: &Next) -> f64 {
        let steady = next.lasts * self.along.map_or_else(|| self.went_along(), |(steady, _)| steady);
        let now = along(next.step(), &next.drawn.turn, &next.next.turn);
        if now > NEARS && nears_as_far() { nearer(steady, now) } else { 0.0 }
    }

    pub(super) fn half_the_way(&self) -> Wide {
        let ahead = looks_to(&self.before_the_hand().now);
        from_fn(|n| f64::from(self.shift[n]) - self.nears * ahead[n] - self.swung[n])
    }

    fn turned_to(&self, next: &Next, part: f64) -> Turn {
        turn::turned_by(&next.drawn.turn, &next.next.turn, part as f32, &self.from)
    }

    fn is_turned_on_to(&self, next: &Turn) -> bool {
        turn::angle(&self.from, next) <= FLICK || self.whirls_on_to(next, LONGER)
    }

    fn whirls_on_to(&self, next: &Turn, longer: f64) -> bool {
        let (before, turns) = (turn::angle(&self.former, &self.from), turn::angle(&self.from, next));
        turns <= WHIRL.min(longer * before) && turn::angle(&self.former, next) >= SAME_WAY * (before + turns)
    }

    fn as_far_as_sorted(&self, next: &Next) -> Option<Goes> {
        if !whirls_on() || !self.whirls_on_to(&next.next.turn, MUCH_LONGER) {
            return None;
        }
        let (edges, sorted) = (self.reach(&self.from), self.reach(&turn::carried(&self.former, &self.from, SORTED_AHEAD as f32)));
        let beyond = |side: usize| match (sorted[side] - edges[side]).to_degrees() {
            by if by > 0.01 => (by + SORTED_SPARE).min(SORTED_MOST),
            _ => 0.0,
        };
        let sorted: [f64; 4] = from_fn(|side| edges[side] + beyond(side).to_radians());
        let is_sorted = |part: f64| self.reach(&self.turned_to(next, part)).into_iter().zip(sorted).all(|(to, end)| to <= end);
        let (mut part, mut past) = (0.0, 0.5);
        for _ in 0..HALVINGS {
            let between = 0.5 * (part + past);
            *(if is_sorted(between) { &mut part } else { &mut past }) = between;
        }
        let left = (0.5 - part) * turn::angle(&self.from, &next.next.turn).to_degrees();
        (part >= LEAST_PART).then_some(Goes::ShortOfTheNext { part, left })
    }

    fn reach(&self, turn: &Turn) -> [f64; 4] {
        let [x, y] = self.lenses[0].scale.map(f64::recip);
        let corners = [[-x, y], [x, y], [-x, -y], [x, -y]].map(|[x, y]| into_view(into_world([x, y, -1.0], turn), &self.from));
        let sides = corners.map(|[x, y, z]| [-x, x, y, -y].map(|aside| aside.atan2(-z)));
        from_fn(|side| sides.iter().map(|sides| sides[side]).fold(f64::NEG_INFINITY, f64::max))
    }

    fn leaves_from(&mut self, by_hand: [f64; 2], arm: Wide) {
        self.first = (by_hand != [0.0; 2]).then(|| {
            let turned = turn::turned_by_hand(&self.from, by_hand);
            (turned, turn::swing(arm, &self.from, &turned))
        });
    }

    pub(super) fn turns_by_hand(&mut self, by_hand: [f64; 2], arm: Wide) {
        if by_hand != [0.0; 2] {
            let turned = turn::turned_by_hand(&self.now, by_hand);
            let alone = std::mem::replace(&mut self.now, turned);
            (self.alone, self.swung) = (Some(alone), turn::swing(arm, &alone, &turned));
            self.by_the_mouse = true;
            self.shift = from_fn(|n| (f64::from(self.shift[n]) + self.swung[n]) as f32);
        }
    }

    fn stops_where_the_title_looked(&mut self, ByHand { drawn, arm, looked, .. }: &ByHand) {
        let Some(looked) = looked else { return };
        let shown = turn::turned_by_hand(&self.from, *drawn);
        let [edges, at_least] = [&self.from, &shown].map(|turn| self.reach(turn));
        let ends: [f64; 4] = from_fn(|side| (edges[side] + looked[side]).max(at_least[side]) + A_HAIR);
        let was_looked_for = |turn: &Turn| self.reach(turn).into_iter().zip(ends).all(|(to, end)| to <= end);
        if was_looked_for(&self.now) {
            return;
        }
        let on_the_way = |part: f64| turn::turned_by(&shown, &self.now, part as f32, &shown);
        let (mut part, mut past) = (0.0, 1.0);
        for _ in 0..HALVINGS {
            let between = 0.5 * (part + past);
            *(if was_looked_for(&on_the_way(between)) { &mut part } else { &mut past }) = between;
        }
        let stops = on_the_way(part);
        let back = turn::swing(*arm, &self.now, &stops);
        self.short_by = turn::angle(&stops, &self.now).to_degrees();
        self.shift = from_fn(|n| (f64::from(self.shift[n]) + back[n]) as f32);
        self.swung = from_fn(|n| self.swung[n] + back[n]);
        self.alone.get_or_insert(self.now);
        self.now = stops;
    }

    fn stays_where_it_was_seen(&mut self) {
        let seen_from = self.seen_first_from();
        let swung = std::mem::replace(&mut self.swung, seen_from);
        self.shift = from_fn(|n| (f64::from(self.shift[n]) - swung[n] + self.swung[n]) as f32);
    }

    pub(super) fn seen_first_from(&self) -> Wide {
        self.first.map_or([0.0; 3], |(_, place)| place)
    }

    pub(super) fn before_the_hand(&self) -> Cow<'_, Camera> {
        self.alone.map_or(Cow::Borrowed(self), |alone| Cow::Owned(Camera { now: alone, ..self.clone() }))
    }

    pub(super) fn turned(&self) -> Option<f64> {
        Some(turn::angle(&self.former, &self.from)).filter(|&turned| turned >= TURNS)
    }

    pub(super) fn stance(&self) -> Stance {
        Stance { turn: self.now, place: from_fn(|n| self.shift[n] - self.minus[n]) }
    }

    pub(super) fn step(&self) -> CameraStep {
        CameraStep { by: wide(self.shift), turned: turn::spin(&self.from, &self.now), zoom: self.zoom(), sight: self.sight() }
    }

    fn sight(&self) -> Option<Sight> {
        let ([title, former], (turn, moved), zoom) = (self.lenses, &self.vectors_to, self.zoom());
        let (first, from) = self.first.unwrap_or((self.from, [0.0; 3]));
        let lens = Lens { scale: from_fn(|n| zoom[n] * title.scale[n]), ..title };
        let to = |turn: &Turn, since: Wide| Way {
            turned: if *turn == self.now { UNTURNED } else { turn::across(&self.now, turn) },
            moved: into_view(since, turn),
        };
        let there = lens.scale.into_iter().chain(former.scale).all(|scale| scale > 0.0) && lens.depth[1] != 0.0;
        there.then(|| Sight {
            lens,
            to_title: to(&first, from_fn(|n| f64::from(self.shift[n]) - from[n])),
            to_former: to(turn, from_fn(|n| f64::from(self.shift[n]) + f64::from(moved[n]))),
            title_scale: title.scale,
            former_scale: former.scale,
            axes: from_fn(|n| wide(column(&first, n))),
        })
    }

    fn leads_to(&self, bytes: &[u8]) -> bool {
        let (former, minus): (Turn, V) = (turned(bytes, FORMER), row(bytes, MINUS));
        let moved = into_world(wide(row(bytes, MOVED)), &former);
        former == self.from && (0..3).all(|n| (moved[n] - f64::from(self.minus[n] - minus[n])).abs() <= 0.01)
    }
}

pub(super) fn before(image: &Image<'_>, seen: &Seen, drawn: &Camera, own: Option<&Camera>, out: &mut Vec<Patch>) -> Result<Camera, Why> {
    let followed = |name: u32| [BLOCK, CULL, HAZE].contains(&name) || name > COPIED;
    let found = read(image, given(image, seen).filter(|&(name, ..)| followed(name)))?;
    let gone = |block: &Found| own.is_some_and(|own| own.blocks.contains(&block.at));
    let next = found.iter().filter(|block| sees(block) && !gone(block) && drawn.leads_to(&block.bytes));
    let next = next.filter(|block| own.is_none_or(|own| turned(&block.bytes, VIEW) == own.from && row::<3>(&block.bytes, MINUS) == own.minus));
    let eye = Eye::main(next);
    let mut camera = match (own, &eye) {
        (Some(own), _) => Camera { blocks: FastSet::default(), ..own.clone() },
        (None, Ok(eye)) => eye.camera(),
        (None, Err(why)) => return Err(*why),
    };
    if eye.as_ref().is_ok_and(|eye| eye.cut(&found, &camera)) {
        return Err(Why::Cut);
    }
    if !(turn::length(from_fn(|n| f64::from(camera.moved[n]) - f64::from(drawn.moved[n]))) <= SHORT_CUT) {
        return Err(Why::Cut);
    }
    camera.lurches |= !camera.goes_on_from(drawn);
    camera.goes_along_after(drawn);
    if let Some(own) = own {
        let one = |&(name, block, _): &Given| ![SHADOWS, LAMPS].contains(&name) && span(name, block.len).is_some();
        camera.blocks.extend(given(image, seen).filter(one).map(|(_, block, _)| block.at).filter(|at| own.blocks.contains(at)));
    }
    let since: Wide = from_fn(|n| f64::from(camera.moved[n]) - f64::from(drawn.shift[n]));
    let spin = drawn.looks_elsewhere().then(|| turn::spin_and_zoom(&drawn.from, &drawn.now, drawn.zoom()));
    let still = drawn.shift == [0.0; 3] && spin.is_none();
    let former = into_view(since, &drawn.now);
    for block in found.iter().filter(|block| eye.as_ref().is_ok_and(|eye| eye.owns(block))) {
        camera.blocks.insert(block.at);
        if still {
            continue;
        }
        let mut now = block.bytes.to_vec();
        put_turn(&mut now, FORMER, &drawn.now);
        put(&mut now, MOVED, &narrow(former));
        zoom_in(&mut now, FORMER_PROJECTION, drawn.zoom());
        multiply(&mut now, FORMER, FORMER_PROJECTION, FORMER_PRODUCT, if spin.is_some() { 0..4 } else { 3..4 });
        push(out, block.at, &block.bytes, &now);
    }
    if camera.blocks.is_empty() {
        return Err(Why::NoCamera);
    }
    for block in found.iter().filter(|block| !still && !gone(block)) {
        let mut now = block.bytes.to_vec();
        match block.name {
            CULL if turned(&now, 0x0C) == camera.from => {
                let moved = into_view(wide(camera.moved), &drawn.from);
                if let Some(mut lens) = lens_before(&block.bytes, &camera.from, &drawn.from, moved, drawn.lenses[0].scale) {
                    zoom_in(&mut lens, 0x00, drawn.zoom());
                    now[0x8C..0xCC].copy_from_slice(&product(&drawn.now, former, &lens));
                }
            }
            HAZE if close(row(&now, 0x40), camera.moved, 1e-3) => {
                put(&mut now, 0x40, &narrow(since));
                if camera.lenses[0].scale != drawn.lenses[0].scale {
                    zoom_numbers(&mut now, HAZE, drawn.lenses[0].scale, drawn.zoom());
                }
                if let Some(spin) = spin.as_ref().filter(|_| rides(&block.bytes, 0x50, ROW, &drawn.from)) {
                    lean(&mut now, 0x50, ROW, 4, spin);
                }
                camera.blocks.insert(block.at);
            }
            copied if copied > COPIED => {
                let moved = wide(camera.moved);
                for at in places(MOVES, copied).filter(|&at| is_its_move(&block.bytes, at, camera.moved, &camera.from)) {
                    put(&mut now, at, &narrow(since));
                }
                for at in places(FORMERS, copied).filter(|&at| leads_back(&block.bytes, at, &drawn.from, moved)) {
                    lead_back(&mut now, at, [moved, since], spin.as_ref());
                }
                camera.blocks.insert(block.at);
            }
            _ => continue,
        }
        push(out, block.at, &block.bytes, &now);
    }
    Ok(camera)
}
