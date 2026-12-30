// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod closed;
mod copies;
mod held;
mod kept;
mod owed;
mod reads;
mod spread;
mod together;
mod watched;

use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use smallvec::SmallVec;
use windows::Win32::Graphics::Direct3D12::{ID3D12CommandList, ID3D12Resource};

pub(in crate::host) use closed::Aside;
pub(super) use copies::Copies;
use kept::Kept;
use together::{Onto, Together};
use held::Held;
use owed::{Side, Under};
use watched::Watched;
#[cfg(test)]
pub(crate) use owed::ONCE_READ_FOR_TEST;
#[cfg(test)]
pub(crate) use reads::ONCE_MADE_FOR_TEST;
pub(crate) use reads::on as reads_are_noted;

use super::hand::{self, Hand};
use super::last_look::{Awaits, When};
use super::next_camera::Aim;
use super::still::by_lamp::Lamps;
use super::strands::{self, Strands};
use super::{Why, carried, far, film, fog, fresh, light, lock, next_body, next_camera, pace, panes, still};
use crate::diag::turns::Turns;
use crate::host::deferred::{Deferred, Filled, Stored};
use crate::host::frame_time::Origin;
use crate::host::{FastMap, Host, HostList, retire};
use crate::memory::fed_heap;
use crate::memory::host_pools::Pool;
use crate::presentation::between::{
    self, Block, Bytes, CameraStep, Drawn, Goes, Image, Next, Off, Own, Patch, Points, Seen, Slows, Standing, Steps, Table, Towards, room,
};
use crate::presentation::between::going::Goings;
use crate::presentation::middle_image;
use crate::raytracing::structures::ahead as structures;
use crate::submission::queue::host_queues::GRAPHICS;

const HALF: f32 = 0.5;
const TABLES_AHEAD: usize = 12;
const PIECES_AHEAD: usize = 8;
const TABLE: usize = 256;
const LINE: usize = 64;
const FIRST_LINES: usize = 8 * LINE;

const TIME: usize = 2;
const NEXT: usize = 4;

const ALIKE_TO: f64 = 3e-4;

static SEEN: [AtomicU64; 2 * NEXT] = [const { AtomicU64::new(0) }; 2 * NEXT];
static LAST: Mutex<Option<(Last, Came)>> = Mutex::new(None);
static STRAYED: Mutex<[Strayed; 4]> = Mutex::new([Strayed::NONE; 4]);
static STAYED: Mutex<BTreeMap<u32, u64>> = Mutex::new(BTreeMap::new());
static BESIDE: AtomicU64 = AtomicU64::new(0);
static SEEN_FROM_BESIDE: AtomicBool = AtomicBool::new(false);

const SLOWING: &str = "COROQ_MIDDLE_IMAGE_SLOWING";
const BLUR: &str = "COROQ_MIDDLE_IMAGE_BLUR";
const BLUR_EVEN: &str = "COROQ_MIDDLE_IMAGE_BLUR_EVEN";

static SLOWS: Mutex<Slows> = Mutex::new(Slows::NONE);
static STRODE: Mutex<Option<Steps>> = Mutex::new(None);
static TURNED: Mutex<LastTurned> = Mutex::new([None; 3]);
static LESS_FAR: AtomicU64 = AtomicU64::new(0);
static LESS_BLURRED: AtomicU64 = AtomicU64::new(0);
static TO_THE_NEXT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static FORESEEN: AtomicU64 = AtomicU64::new(0);
static SHORT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
const FINER: f64 = 1e3;
static LURCHED: AtomicU64 = AtomicU64::new(0);
static LEAPT: AtomicU64 = AtomicU64::new(0);
static LED: AtomicU64 = AtomicU64::new(0);
static NEARED: AtomicU64 = AtomicU64::new(0);

const OWN_TABLES: &str = "COROQ_MIDDLE_IMAGE_OWN_TABLES";
static LEFT_THERE: AtomicU64 = AtomicU64::new(0);

const TABLES: &str = "COROQ_MIDDLE_IMAGE_TABLES";
const LISTS: usize = 0;
const TIME_TO_CLOSE: usize = 1;
const ALIKE: usize = 2;
const UNLIKE: usize = 3;
static CLOSED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tables {
    OnceSent,
    OnceClosed,
    Checked,
}

fn tables_by(value: Option<&str>, looks: bool) -> Tables {
    match value.map(str::trim) {
        Some("0" | "off" | "false") => Tables::OnceSent,
        Some("check") => Tables::Checked,
        _ if looks => Tables::Checked,
        _ => Tables::OnceClosed,
    }
}

fn tables() -> Tables {
    static TURNS: Turns = Turns::of(TABLES);
    static ASKED: OnceLock<Tables> = OnceLock::new();
    let asked = *ASKED.get_or_init(|| tables_by(std::env::var(TABLES).ok().as_deref(), reads::on()));
    if TURNS.on() { asked } else { Tables::OnceSent }
}

fn asked(switch: &str) -> bool {
    std::env::var(switch).is_ok_and(|asked| matches!(asked.trim(), "1" | "on" | "true"))
}

fn slowing() -> bool {
    static TURNS: Turns = Turns::of(SLOWING);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| asked(SLOWING)) && TURNS.on()
}

fn blurs_less() -> bool {
    static TURNS: Turns = Turns::of(BLUR);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| middle_image::brings(BLUR)) && TURNS.on()
}

fn blurs_as_the_two_beside() -> bool {
    static TURNS: Turns = Turns::of(BLUR_EVEN);
    static ASKED: OnceLock<bool> = OnceLock::new();
    let is_off = |asked: String| matches!(asked.trim(), "0" | "off" | "false");
    *ASKED.get_or_init(|| !std::env::var(BLUR_EVEN).is_ok_and(is_off)) && TURNS.on()
}

fn leaves_the_tables_of_others() -> bool {
    static TURNS: Turns = Turns::of(OWN_TABLES);
    static ASKED: OnceLock<bool> = OnceLock::new();
    let is_on = |asked: String| matches!(asked.trim(), "1" | "on" | "true");
    *ASKED.get_or_init(|| std::env::var(OWN_TABLES).is_ok_and(is_on)) && TURNS.on()
}

fn places_of_others(seen: &Seen) -> Vec<Range<u64>> {
    if leaves_the_tables_of_others() { between::places_of_others(seen) } else { Vec::new() }
}

fn blurs_since(since: f32) -> Option<f32> {
    blurs_less().then(|| if blurs_as_the_two_beside() { HALF } else { since })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Came {
    Ahead,
    Late,
    #[default]
    Never,
    Foreseen,
}

impl Came {
    fn of(goes: Goes, next: Asked) -> Came {
        match next {
            _ if goes.towards_the_next().is_none() => Came::Never,
            Asked::AtOnce => Came::Ahead,
            Asked::Late => Came::Late,
            Asked::Foreseen | Asked::Refused => Came::Foreseen,
            Asked::NotYet => Came::Never,
        }
    }

    fn filmed(self) -> film::Kind {
        match self {
            Came::Ahead => film::Kind::KnownAhead,
            Came::Late => film::Kind::KnownLate,
            Came::Never => film::Kind::AsItWent,
            Came::Foreseen => film::Kind::Foreseen,
        }
    }
}

#[derive(Clone, Copy)]
struct Strayed {
    images: u32,
    off: [[f64; 2]; 2],
}

impl Strayed {
    const NONE: Strayed = Strayed { images: 0, off: [[0.0; 2]; 2] };

    fn by(&mut self, off: [Off; 2]) {
        self.images += 1;
        for (sum, Off { metres, degrees }) in self.off.iter_mut().zip(off) {
            sum[0] += 100.0 * metres;
            sum[1] += degrees;
        }
    }

    fn and(self, other: Strayed) -> Strayed {
        let off = std::array::from_fn(|by| std::array::from_fn(|n| self.off[by][n] + other.off[by][n]));
        Strayed { images: self.images + other.images, off }
    }

    fn each(&self) -> [[f64; 2]; 2] {
        self.off.map(|sums| sums.map(|sum| sum / f64::from(self.images.max(1))))
    }

    fn all_said(all: [Strayed; 4]) -> String {
        let whole = all.into_iter().fold(Strayed::NONE, Strayed::and).said();
        let [ahead, late, never, foreseen] = all.map(|of| format!("{} {:.3} degrees off", of.images, of.each()[0][1]));
        let foreseen = match all[Came::Foreseen as usize].images {
            0 => String::new(),
            _ => format!(", {foreseen} where the mouse turned it"),
        };
        format!("{whole}: {ahead} with the next camera known ahead, {late} with one that came as they waited, {never} without it{foreseen}")
    }

    fn said(&self) -> String {
        let [[centimetres, degrees], [centimetres_by_half, degrees_by_half]] = self.each();
        format!(
            "{centimetres:.1} cm and {degrees:.3} degrees from where the camera was half way to the next image \
             ({centimetres_by_half:.1} and {degrees_by_half:.3} by half of its last step), over {} images",
            self.images
        )
    }
}

pub(super) enum Last {
    Drawn(Drawn),
    #[cfg(test)]
    ForTest,
}

#[cfg(test)]
pub(crate) type Moves = fn(&Image<'_>, f32) -> Vec<Patch>;

#[cfg(test)]
pub(crate) static MOVES_FOR_TEST: std::sync::OnceLock<Moves> = std::sync::OnceLock::new();
#[cfg(test)]
pub(crate) static GOINGS_FOR_TEST: std::sync::OnceLock<fn(&[&[Patch]]) -> Goings> = std::sync::OnceLock::new();
#[cfg(test)]
pub(crate) static RAYS_FOR_TEST: std::sync::OnceLock<fn() -> Vec<u8>> = std::sync::OnceLock::new();
#[cfg(test)]
pub(crate) static CAMERA_FOR_TEST: std::sync::OnceLock<fn() -> CameraStep> = std::sync::OnceLock::new();
#[cfg(test)]
pub(crate) static WIDEST_STEP_FOR_TEST: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
#[cfg(test)]
pub(crate) static BODIES_GO_ON_FOR_TEST: std::sync::OnceLock<()> = std::sync::OnceLock::new();
#[cfg(test)]
pub(crate) static ONLY_GUESSES_FOR_TEST: std::sync::OnceLock<()> = std::sync::OnceLock::new();
#[cfg(test)]
pub(crate) static BESIDE_FOR_TEST: std::sync::OnceLock<Vec<Range<u64>>> = std::sync::OnceLock::new();
#[cfg(test)]
pub(crate) static LOOK_FAILS_FOR_TEST: std::sync::OnceLock<fn() -> bool> = std::sync::OnceLock::new();

impl Last {
    fn lurches(&self) -> bool {
        match self {
            Last::Drawn(drawn) => drawn.lurches(),
            #[cfg(test)]
            Last::ForTest => false,
        }
    }

    fn drawn(&self) -> Option<&Drawn> {
        match self {
            Last::Drawn(drawn) => Some(drawn),
            #[cfg(test)]
            Last::ForTest => None,
        }
    }

    fn goings(&self, image: &Image<'_>, seen: &Seen, patches: &[&[Patch]]) -> Option<Goings> {
        match self {
            Last::Drawn(drawn) => drawn.goings(image, seen, patches),
            #[cfg(test)]
            Last::ForTest => GOINGS_FOR_TEST.get().map(|goings| goings(patches)),
        }
    }

    fn drawn_mut(&mut self) -> Option<&mut Drawn> {
        match self {
            Last::Drawn(drawn) => Some(drawn),
            #[cfg(test)]
            Last::ForTest => None,
        }
    }

    fn strode(&self) -> Option<Steps> {
        match self {
            Last::Drawn(drawn) => Some(drawn.strode().clone()),
            #[cfg(test)]
            Last::ForTest => None,
        }
    }

    fn ahead(&self) -> Option<f32> {
        match self {
            Last::Drawn(drawn) => Some(drawn.ahead()),
            #[cfg(test)]
            Last::ForTest => None,
        }
    }

    fn once_left_out(&self) -> Option<Last> {
        let leaps = self.drawn().filter(|drawn| drawn.leaps())?;
        Some(Last::Drawn(leaps.once_left_out()))
    }

    fn goes(&self) -> Goes {
        match self {
            Last::Drawn(drawn) => drawn.goes(),
            #[cfg(test)]
            Last::ForTest => Goes::AsItWent,
        }
    }

    fn stance(&self) -> Option<between::Stance> {
        match self {
            Last::Drawn(drawn) => Some(drawn.stance()),
            #[cfg(test)]
            Last::ForTest => None,
        }
    }

    fn blurs_less(&self) -> bool {
        match self {
            Last::Drawn(drawn) => drawn.blurs_less(),
            #[cfg(test)]
            Last::ForTest => false,
        }
    }

    fn rays(&self) -> Vec<u8> {
        match self {
            Last::Drawn(drawn) => drawn.rays(),
            #[cfg(test)]
            Last::ForTest => RAYS_FOR_TEST.get().map_or_else(Vec::new, |rays| rays()),
        }
    }
}

fn given(image: &Image<'_>) -> Result<Seen, between::Why> {
    #[cfg(test)]
    if MOVES_FOR_TEST.get().is_some() {
        return Ok(Seen::default());
    }
    let mut seen = image.seen()?;
    seen.only_instances_in(fed_heap::holds);
    seen.lies_in(fed_heap::span());
    Ok(seen)
}

fn beside_the_heap(seen: &Seen) -> Vec<Range<u64>> {
    #[cfg(test)]
    if let Some(blocks) = BESIDE_FOR_TEST.get() {
        return blocks.clone();
    }
    seen.beside_the_heap()
}

fn further_on(
    image: &Image<'_>, seen: &Seen, by: f32, since: f32, known: (Option<&Own>, Option<&Steps>), slows: Option<&mut Slows>,
    next: Option<Towards<'_>>,
) -> Result<(Vec<Patch>, Last), between::Why> {
    #[cfg(test)]
    if let Some(moves) = MOVES_FOR_TEST.get() {
        return Ok((moves(image, by), Last::ForTest));
    }
    #[cfg(test)]
    if LOOK_FAILS_FOR_TEST.get().is_some_and(|fails| fails()) {
        return Err(between::Why::Unread);
    }
    let (patches, drawn) = between::patches(image, seen, by, known, slows, next, blurs_since(since))?;
    let patches = super::lamps::moved(image, seen, &drawn, patches);
    Ok((patches, Last::Drawn(drawn)))
}

fn after(image: &Image<'_>, seen: &Seen, last: &mut Last, own: &mut Option<Own>) -> Result<Vec<Patch>, between::Why> {
    match last {
        Last::Drawn(drawn) => between::before(image, seen, drawn, own),
        #[cfg(test)]
        Last::ForTest => Ok(MOVES_FOR_TEST.get().map_or_else(Vec::new, |moves| moves(image, -1.0))),
    }
}

fn found(patches: &[Patch], spent: Duration) -> [u64; NEXT] {
    let bytes: usize = patches.iter().map(|patch| patch.now.len()).sum();
    [patches.len() as u64, bytes as u64, spent.as_micros() as u64, 1]
}

fn count(from: usize, found: [u64; NEXT]) {
    SEEN[from..].iter().zip(found).for_each(|(count, found)| _ = count.fetch_add(found, Ordering::Relaxed));
}

pub(super) fn taken() -> String {
    let [places, bytes, time, images, next_places, next_bytes, next_time, next] =
        SEEN.each_ref().map(|count| count.swap(0, Ordering::Relaxed));
    let each = |sum: u64, of: u64| sum as f64 / of.max(1) as f64;
    let met = structures::met_since().map(|met| {
        let [met, beside, changed] = met.map(|met| each(met.into(), images));
        format!(
            ", {met:.0} instances of the ray tracing with them ({beside:.0} more within a metre; {changed:.0} placed as the \
             title's image had them, its table no longer has them so)"
        )
    });
    let less_far = match LESS_FAR.swap(0, Ordering::Relaxed) {
        0 => String::new(),
        less_far => format!(", {less_far} of them less far, their camera slowed down ({SLOWING})"),
    };
    let blurred = match LESS_BLURRED.swap(0, Ordering::Relaxed) {
        0 => String::new(),
        blurred => format!(", the title's motion blur as long as one picture shown in {blurred} of them ({BLUR})"),
    };
    let turned = match between::directions_taken() {
        [0, 0] => String::new(),
        turned => {
            let [turned, copied] = turned.map(|turned| each(turned, images));
            format!(
                ", the directions through the screen turned in {turned:.1} places and {copied:.1} blocks copied to the card ({})",
                between::DIRECTIONS_GO_ON
            )
        }
    };
    let mended = match between::mended_taken() {
        [0, 0, 0, 0] => String::new(),
        [unknown, another, rows, directions] => format!(
            ", the products of {unknown} lenses turned though no camera had them, of {another} though another was known for them, \
             {rows} of their rows and {directions} directions though their last digits were not the camera's"
        ),
    };
    let astray = match between::astray_taken() {
        0 => String::new(),
        lenses => format!(", {lenses} lenses with the camera's rows and another's product left as they were"),
    };
    let zoomed = match between::zoomed_taken() {
        [0, 0] => String::new(),
        [next, went] => format!(
            ", {next} of them through a lens half way to the title's next one and {went} through one that went on as it did ({})",
            between::ZOOM_GOES_ON,
        ),
    };
    let to_the_next = match TO_THE_NEXT.each_ref().map(|count| count.swap(0, Ordering::Relaxed)) {
        [0, 0, 0, 0] => String::new(),
        [at_once, late, unlike, never] => format!(
            ", {at_once} of them half way to the camera the title had chosen for the next image, {late} to one it chose while the \
             card was at work, {unlike} as it went, the one chosen did not follow the one drawn, {never} as it went, none was chosen \
             in time ({})",
            next_camera::SWITCH
        ),
    };
    let foreseen = match FORESEEN.swap(0, Ordering::Relaxed) {
        0 => String::new(),
        foreseen => format!(", {foreseen} of them half way to where the mouse turned the camera ({})", next_camera::FORESEEN),
    };
    let short = match SHORT.each_ref().map(|count| count.swap(0, Ordering::Relaxed)) {
        [0, ..] => String::new(),
        [short, part, left, most] => format!(
            ", {short} of them {:.0}% of the way to the middle, as far as the title looked beyond its edges for a camera that turned \
             round much faster next, {:.1} degrees short of it and {:.1} at most ({})",
            100.0 * each(part, short) / FINER,
            each(left, short) / FINER,
            most as f64 / FINER,
            between::WHIRLS_ON
        ),
    };
    let traced = match between::traced_taken() {
        [0, 0] => String::new(),
        [moved, crossed] => format!(
            ", {:.1} lamps and doors of the ray tracing with the camera, {crossed} times over the edge of its cells ({})",
            each(moved, images),
            between::TRACED_LIGHTS
        ),
    };
    let stayed: String = std::mem::take(&mut *lock(&STAYED))
        .into_iter()
        .map(|(number, many)| format!(", {:.1} of number {number} left as the title has it, outside its graphics heap", each(many, images)))
        .collect();
    let beside = match BESIDE.swap(0, Ordering::Relaxed) {
        0 => String::new(),
        beside => format!(", {:.1} of them outside the title's graphics heap", each(beside, images)),
    };
    let closed = match CLOSED.each_ref().map(|count| count.swap(0, Ordering::Relaxed)) {
        [0, _, 0, 0] => String::new(),
        [0, _, alike, unlike] => {
            format!("; of the tables read aside, {unlike} of {} said something else once sent ({TABLES}=check)", alike + unlike)
        }
        [lists, time, alike, unlike] => {
            let checked = match alike + unlike {
                0 => String::new(),
                all => format!(", {unlike} of {all} said something else once sent"),
            };
            format!(
                "; the tables of {:.0} lists read as the title closed each, in {:.2} ms by the threads that record them{checked} \
                 ({TABLES}: 0 once they are sent, check to compare)",
                each(lists, images),
                each(time, images) / 1e6
            )
        }
    };
    let bones = between::bones_taken() + &between::cloth_taken() + &next_body::taken();
    let instances = match between::instances_taken() {
        [0, 0, 0] => String::new(),
        [together, alone, turned] => format!(
            ", {:.0} of them wheels or things drawn together with others, {:.0} drawn once more alone, as the marks on them are{}",
            each(together, images),
            each(alone, images),
            match turned {
                0 => String::new(),
                turned => format!(", {:.0} wheels whose motion blur the image after was told a part of", each(turned, images)),
            }
        ),
    };
    let instances = match LEFT_THERE.swap(0, Ordering::Relaxed) {
        0 => instances,
        left => format!("{instances}, {:.0} not put back where another image is written ({OWN_TABLES})", each(left, images)),
    };
    let culled = match between::culled_taken() {
        0 => String::new(),
        culled => format!(", {:.0} records by which what is hidden is left out", each(culled, images)),
    };
    let grown = match strands::taken() {
        [0, 0] => String::new(),
        [points, 0] => format!(", {:.0} points of hair a part of their own step on", each(points, images)),
        [points, left] => format!(
            ", {:.0} points of hair a part of their own step on and {:.0} left where the title has them",
            each(points, images),
            each(left, images)
        ),
    };
    let hair = match strands::told_taken() {
        0 => String::new(),
        points => format!(", {:.0} points of hair told where the image before had them", each(points, images)),
    };
    let lurched = match LURCHED.swap(0, Ordering::Relaxed) {
        0 => String::new(),
        lurched => format!(", {lurched} of them though their camera turned or set off at once, the next one being known"),
    };
    let neared = match NEARED.swap(0, Ordering::Relaxed) {
        0 => String::new(),
        neared => format!(", {neared} as near as the next one, whose camera draws nearer at once ({})", between::NEARS_AT_ONCE),
    };
    let led = match LED.swap(0, Ordering::Relaxed) {
        0 => String::new(),
        led => format!(", {led} as far as the title looked for a camera the hand turned much faster at once ({})", between::STARTS_SHOWN),
    };
    let leapt = match LEAPT.swap(0, Ordering::Relaxed) {
        0 => String::new(),
        leapt => format!(", {leapt} left out, their camera leaping aside to the next one ({})", between::LEAPS_SHOWN),
    };
    format!(
        "{:.0} places ({:.1} KB) moved half a step on in each, found in {:.2} ms\
         {instances}{culled}{grown}{hair}{less_far}{to_the_next}{short}{foreseen}{lurched}{neared}{led}{leapt}{blurred}{turned}{mended}{astray}{zoomed}{traced}{beside}{stayed}{bones}{}; \
         {:.1} ({:.1} KB) told of it in each image after, found in {:.2} ms; {}{closed}{}{}{}",
        each(places, images),
        each(bytes, images) / 1024.0,
        each(time, images) / 1e3,
        met.unwrap_or_default(),
        each(next_places, next),
        each(next_bytes, next) / 1024.0,
        each(next_time, next) / 1e3,
        Strayed::all_said(std::mem::replace(&mut *lock(&STRAYED), [Strayed::NONE; 4])),
        kept::taken(images),
        together::taken(images) + &spread::taken(images) + &closed::taken(images),
        owed::taken() + &watched::taken() + &held::taken() + &reads::taken(),
    )
}

#[cfg(test)]
pub(super) fn bones_back_for_test(host: &Host, number: u64, posed: &[(u64, Vec<u8>)]) -> Option<ID3D12CommandList> {
    let owed: Vec<_> = posed.iter().map(|(at, was)| Patch { at: *at, was: (&was[..]).into(), now: (&was[..]).into() }).collect();
    owed::goes_back(host, number, &owed)
}

#[cfg(test)]
pub(crate) fn bones_back_said_for_test() -> String {
    owed::taken()
}

pub(super) fn looks_at_the_card() -> bool {
    held::on()
}

pub(super) fn went_back(ends: u64) {
    held::went_back(ends);
}

pub(super) fn landed(done: u64) {
    watched::landed(done);
    held::landed(done);
    reads::landed(done);
}

pub(super) fn drawn(moved: Option<Moved>) {
    if let Some(Moved { drawn, stayed, beside, kept, next, found, strands, .. }) = &moved {
        count(0, *found);
        let towards = drawn.goes() == Goes::ToTheNext && matches!(next, Asked::AtOnce | Asked::Late);
        next_body::drawn(towards, drawn.drawn().and_then(Drawn::body));
        kept.count(found[0], found[TIME]);
        strands.iter().for_each(Strands::count);
        BESIDE.fetch_add(*beside, Ordering::Relaxed);
        stayed.iter().for_each(|number| *lock(&STAYED).entry(*number).or_default() += 1);
        let goes = match (drawn.goes(), next) {
            (Goes::LessFar, Asked::NotYet) => Some(&LESS_FAR),
            (_, Asked::NotYet) => next_camera::wanted().then_some(&TO_THE_NEXT[3]),
            (Goes::ShortOfTheNext { part, left }, _) => {
                SHORT[1].fetch_add((2.0 * part * FINER) as u64, Ordering::Relaxed);
                SHORT[2].fetch_add((left * FINER) as u64, Ordering::Relaxed);
                SHORT[3].fetch_max((left * FINER) as u64, Ordering::Relaxed);
                Some(&SHORT[0])
            }
            (Goes::ToTheNext, Asked::AtOnce) => Some(&TO_THE_NEXT[0]),
            (Goes::ToTheNext, Asked::Late) => Some(&TO_THE_NEXT[1]),
            (Goes::ToTheNext, Asked::Foreseen | Asked::Refused) => Some(&FORESEEN),
            (_, Asked::Foreseen) => Some(&TO_THE_NEXT[3]),
            _ => Some(&TO_THE_NEXT[2]),
        };
        goes.into_iter().for_each(|count| _ = count.fetch_add(1, Ordering::Relaxed));
        LESS_BLURRED.fetch_add(u64::from(drawn.blurs_less()), Ordering::Relaxed);
        LURCHED.fetch_add(u64::from(drawn.lurches()), Ordering::Relaxed);
        if drawn.drawn().is_some_and(Drawn::is_led) {
            LED.fetch_add(1, Ordering::Relaxed);
            crate::diag::shown_snaps::hand_turns_much_faster_at_once();
        }
        NEARED.fetch_add(u64::from(drawn.drawn().is_some_and(Drawn::nears_at_once)), Ordering::Relaxed);
        let (stance, short_by) = (drawn.stance(), drawn.drawn().map_or(0.0, Drawn::short_by));
        pace::shown().into_iter().for_each(|image| fresh::between_is_drawn(image, stance.as_ref(), short_by));
    }
    owed::leaves(moved.as_ref().map(|moved| (&moved.drawn, moved.under)));
    *lock(&LAST) = moved.map(|moved| {
        let came = Came::of(moved.drawn.goes(), moved.next);
        if let Some(stance) = moved.drawn.stance() {
            film::drawn(stance, came.filmed());
            if matches!(moved.next, Asked::NotYet | Asked::Foreseen) {
                next_camera::went_without_it(stance, came == Came::Foreseen);
            }
        }
        (moved.drawn, came)
    });
}

enum Part {
    Read(Seen),
    Unread(Vec<Table>),
}

impl Part {
    fn of(work: &mut Deferred) -> Option<Part> {
        if let Some(aside) = work.read_aside.take() {
            (work.tables, work.seen) = aside.answers();
        }
        match work.seen.take() {
            Some(seen) => {
                if tables() == Tables::Checked {
                    CLOSED[if named_in(&work.tables).as_ref() == Ok(&seen) { ALIKE } else { UNLIKE }].fetch_add(1, Ordering::Relaxed);
                }
                Some(Part::Read(seen))
            }
            None if work.tables.is_empty() => None,
            None => Some(Part::Unread(work.tables.clone())),
        }
    }

    fn weighs(&self) -> usize {
        match self {
            Part::Read(seen) => seen.weighs(),
            Part::Unread(tables) => tables.len(),
        }
    }

    fn seen(&self) -> Result<Cow<'_, Seen>, between::Why> {
        match self {
            Part::Read(seen) => Ok(Cow::Borrowed(seen)),
            Part::Unread(tables) => named_in(tables).map(Cow::Owned),
        }
    }
}

fn named_in(tables: &[Table]) -> Result<Seen, between::Why> {
    Read { tables, copied: &[], told: &[], over: [&[]; 2], filled: &[] }.image(given)
}

pub(super) fn closes(list: &HostList) {
    let mut work = list.deferred();
    if work.tables.is_empty() || tables() == Tables::OnceSent {
        return;
    }
    let tables = std::mem::take(&mut work.tables);
    if closed::wanted(&tables) {
        work.read_aside = Some(closed::given(tables));
        return;
    }
    drop(work);
    let since = Instant::now();
    let seen = named_in(&tables).ok();
    CLOSED[TIME_TO_CLOSE].fetch_add(since.elapsed().as_nanos() as u64, Ordering::Relaxed);
    CLOSED[LISTS].fetch_add(1, Ordering::Relaxed);
    let mut work = list.deferred();
    (work.tables, work.seen) = (tables, seen);
}

fn joined(parts: &[Part]) -> Result<Seen, between::Why> {
    let parts = parts.iter().map(Part::seen).collect::<Result<Vec<_>, _>>()?;
    Ok(Seen::joined(parts.iter().map(|part| &**part)))
}

#[derive(Default)]
pub(super) struct Ahead {
    before: Option<Last>,
    came: Came,
    parts: Vec<Part>,
    filled: Vec<Filled>,
    filled_in: Vec<(u64, usize)>,
    copied: Vec<Block>,
    own: Option<Own>,
    strode: Option<Steps>,
    as_sent: held::AsSent,
    owed: Vec<Patch>,
    under: Under,
    told: Vec<Patch>,
    was_told: bool,
    telling: Duration,
    cut: bool,
    stood: bool,
    stands: Option<(Next, Standing)>,
    fresh: Vec<Patch>,
    from_beside: bool,
    hair: Hair,
    lamps: Lamps,
    looked: Option<Arc<Mutex<reads::Looked>>>,
}

#[derive(Default)]
struct Hair {
    grown: bool,
    told: Vec<Range<u64>>,
}

impl Hair {
    fn grows(&mut self) {
        *self = Hair { grown: true, told: Vec::new() };
    }

    fn yet_to_be_told(&self, mut points: Vec<Points>) -> Vec<Points> {
        points.retain(|of| {
            let place = of.place();
            self.grown && self.told.iter().all(|told| told.end <= place.start || place.end <= told.start)
        });
        points
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    NotYet,
    Foreseen,
    AtOnce,
    Late,
    Refused,
}

fn is_lost_behind_the_hand(turned: bool, goes: Goes) -> bool {
    turned && goes.towards_the_next().is_none()
}

pub(super) struct Moved {
    drawn: Last,
    seen: Seen,
    stayed: Vec<u32>,
    beside: u64,
    kept: Kept,
    turned: bool,
    next: Asked,
    awaits_its_body: bool,
    awaits_the_hand: bool,
    towards: Option<Aim>,
    found: [u64; NEXT],
    now: Option<Pieces>,
    was: Option<Pieces>,
    rays: Vec<u8>,
    carried: Option<Vec<u8>>,
    filled: Vec<(u64, Put)>,
    strands: Option<Strands>,
    posed: [Option<Pieces>; 2],
    watched: Option<Watched>,
    held: Option<Held>,
    looked: Option<Arc<Mutex<reads::Looked>>>,
    lamps: u64,
    owed: Vec<Patch>,
    under: Under,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Again {
    Not,
    Whole,
    Body,
}

struct Put {
    to: usize,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy)]
pub(super) struct Added {
    parts: usize,
    filled: usize,
    copied: usize,
    grows_hair: bool,
    pub(super) weighs: usize,
}

struct Turned {
    next: Next,
    patches: Vec<Patch>,
    standing: Standing,
    copies: RefCell<Copies>,
    first: bool,
}

pub(super) struct Said {
    lists: SmallVec<[ID3D12CommandList; 2]>,
    filled: Vec<Put>,
    from_beside: bool,
    gives_up: Option<Why>,
    back: Vec<Patch>,
}

impl Said {
    fn goes(&self, host: &Host, number: u64) {
        let back = owed::goes_back(host, number, &self.back);
        for list in self.lists.iter().cloned().chain(back) {
            unsafe { host.execute_lists_from(Origin::Small, GRAPHICS, &[Some(list)]) };
        }
        self.filled.iter().for_each(Put::put);
    }
}

impl Put {
    fn put(&self) {
        unsafe { std::ptr::copy_nonoverlapping(self.bytes.as_ptr(), self.to as *mut u8, self.bytes.len()) };
    }
}

type Beside<'a> = (&'a ID3D12Resource, &'a [u8]);

#[derive(Default)]
struct Pieces {
    onto: Vec<Onto>,
    bytes: Vec<u8>,
}

impl Pieces {
    fn of<'a>(
        pieces: impl Iterator<Item = (u64, &'a [u8])>, copies: &mut Copies, apart: &mut Vec<Range<u64>>,
    ) -> Option<Pieces> {
        let (mut all, mut places, mut last) = (Pieces::default(), FastMap::default(), (0, 0));
        for (at, bytes) in pieces {
            let part = at..at + bytes.len() as u64;
            let Some((copy, to)) = copies.holding(&part) else {
                apart.push(part);
                continue;
            };
            let of = Arc::as_ptr(copy) as usize;
            if last.0 != of {
                let new = || {
                    all.onto.push((copy.clone(), Vec::new()));
                    all.onto.len() - 1
                };
                last = (of, *places.entry(of).or_insert_with(new));
            }
            all.onto[last.1].1.push((to, all.bytes.len(), bytes.len()));
            all.bytes.extend_from_slice(bytes);
        }
        (!all.onto.is_empty()).then_some(all)
    }

    fn beside_the_heap(&self) -> usize {
        self.onto.iter().filter(|(copy, _)| !copy.fed()).map(|(_, places)| places.len()).sum()
    }

    fn copied(
        &self, host: &Host, (number, name): (u64, &'static str), besides: &[Beside<'_>], side: Side,
    ) -> Result<ID3D12CommandList, Why> {
        let mut bytes = Cow::Borrowed(&self.bytes[..]);
        let besides: Vec<_> = besides
            .iter()
            .filter(|(_, told)| !told.is_empty())
            .map(|&(to, told)| {
                let from = bytes.len();
                bytes.to_mut().extend_from_slice(told);
                (to, from, told.len())
            })
            .collect();
        let (together, table) = (Together::of(&self.onto), bytes.len().next_multiple_of(TABLE));
        let size = together.as_ref().map_or(bytes.len(), |together| table + together.len());
        let (upload, data) = host.upload_buffer(Pool::Upload, size as u64).ok_or(Why::Room)?;
        unsafe { data.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len()) };
        together.iter().for_each(|together| together.is_told(unsafe { data.add(table) }));
        let held = self.onto.iter().map(|(copy, _)| copy.clone()).collect();
        held::written(&self.onto, &self.bytes, (number, name), side);
        let list = host.recorded_beside(number, name, held, |list| {
            for (n, (copy, places)) in self.onto.iter().enumerate() {
                if together.as_ref().is_some_and(|together| together.writes(n)) {
                    continue;
                }
                let to: &ID3D12Resource = &copy.buffer;
                for &(on_the_card, from, len) in places {
                    unsafe { list.CopyBufferRegion(to, on_the_card, &upload, from as u64, len as u64) };
                }
            }
            for &(to, from, len) in &besides {
                unsafe { list.CopyBufferRegion(to, 0, &upload, from as u64, len as u64) };
            }
            together.iter().for_each(|together| together.record(list, &self.onto, &upload, table as u64));
        });
        retire(upload);
        list.ok_or(Why::Room)
    }
}

fn end(patch: &Patch) -> u64 {
    patch.at + patch.now.len() as u64
}

pub(super) fn within(laid: &[Patch], from: u64, to: u64) -> &[Patch] {
    let left = &laid[laid.partition_point(|patch| end(patch) <= from)..];
    &left[..left.iter().take_while(|patch| patch.at < to).count()]
}

pub(super) fn laid_over(laid: &[Patch], at: u64, bytes: &mut [u8]) {
    let to = at + bytes.len() as u64;
    for patch in within(laid, at, to) {
        let (from, to) = (patch.at.max(at), end(patch).min(to));
        let of = &patch.now[(from - patch.at) as usize..(to - patch.at) as usize];
        bytes[(from - at) as usize..(to - at) as usize].copy_from_slice(of);
    }
}

fn left_of<'a>(patch: &Patch, bytes: &'a [u8], by: &[Patch]) -> SmallVec<[(u64, &'a [u8]); 1]> {
    let mut from = patch.at;
    let mut left = SmallVec::new();
    for (at, to) in within(by, patch.at, end(patch)).iter().map(|by| (by.at, end(by))).chain([(end(patch), u64::MAX)]) {
        if from < at {
            left.push((from, &bytes[(from - patch.at) as usize..(at - patch.at) as usize]));
        }
        from = from.max(to);
    }
    left
}

fn is_of_another(patch: &Patch, others: &[Range<u64>]) -> bool {
    others.iter().any(|place| place.contains(&patch.at))
}

fn as_the_title_left_them<'a>(
    moved: &'a [Patch], told: &'a [Patch], others: &'a [Range<u64>],
) -> impl Iterator<Item = (u64, &'a [u8])> {
    let goes_back = |patch: &&Patch| !patch.stays() && !is_of_another(patch, others);
    let kept = |patch: &'a Patch| left_of(patch, &patch.was, told);
    told.iter().filter(goes_back).map(|patch| (patch.at, &patch.was[..])).chain(moved.iter().filter(goes_back).flat_map(kept))
}

fn as_the_title_builds() -> Option<Beside<'static>> {
    structures::told().map(|to| (to, &structures::AS_THE_TITLE_BUILDS[..]))
}

fn places_of<'a>(patches: impl IntoIterator<Item = &'a Patch>) -> impl Iterator<Item = Range<u64>> {
    patches.into_iter().map(|patch| patch.at..end(patch))
}

fn as_posed(patch: &Patch) -> (u64, &[u8]) {
    (patch.at, &patch.was)
}

fn joined_with(mut told: Vec<Patch>, open: Vec<Patch>) -> Vec<Patch> {
    if !open.is_empty() {
        told.extend(open);
        told.sort_unstable_by_key(|patch| patch.at);
    }
    told
}

fn stays_as_put_back(patch: &Patch) -> Patch {
    Patch { at: patch.at, was: Bytes::default(), now: patch.was.clone() }
}

pub(super) fn back(patch: &Patch) -> Patch {
    Patch { at: patch.at, was: patch.was.clone(), now: patch.was.clone() }
}

fn taken_back(first: &[Patch], moved: &mut Vec<Patch>) {
    let as_it_was = |(at, was): (u64, &[u8])| Patch { at, was: was.into(), now: was.into() };
    let left: Vec<Patch> = first.iter().flat_map(|patch| left_of(patch, &patch.was, moved)).map(as_it_was).collect();
    if !left.is_empty() {
        moved.extend(left);
        moved.sort_unstable_by_key(|patch| patch.at);
    }
}

struct Laid<'a> {
    patches: &'a [Patch],
    places: Vec<[u64; 2]>,
    last: Cell<usize>,
}

impl<'a> Laid<'a> {
    fn of(patches: &'a [Patch]) -> Laid<'a> {
        Laid { patches, places: patches.iter().map(|patch| [patch.at, end(patch)]).collect(), last: Cell::default() }
    }

    fn within(&self, from: u64, to: u64) -> &'a [Patch] {
        let ends_after = |n: usize| self.places.get(n).is_none_or(|&[_, end]| end > from);
        let follows = |n: usize| n.checked_sub(1).is_none_or(|before| !ends_after(before));
        let last = self.last.get();
        let first = if follows(last) && ends_after(last) { last } else { self.places.partition_point(|&[_, end]| end <= from) };
        self.last.set(first);
        let many = self.places[first..].iter().take_while(|&&[at, _]| at < to).count();
        &self.patches[first..first + many]
    }
}

fn filled_with<'a>(filled: &'a [Filled], laid: &'a [Patch]) -> impl Iterator<Item = Put> + 'a {
    filled_among(filled, move |from, to| within(laid, from, to))
}

fn filled_among<'a>(filled: &'a [Filled], within: impl Fn(u64, u64) -> &'a [Patch] + 'a) -> impl Iterator<Item = Put> + 'a {
    filled.iter().flat_map(move |&Filled { from, to, len }| {
        let (at, until) = (from as u64, (from + len) as u64);
        within(at, until).iter().map(move |patch| {
            let (from, until) = (patch.at.max(at), end(patch).min(until));
            Put { to: to + (from - at) as usize, bytes: patch.now[(from - patch.at) as usize..(until - patch.at) as usize].to_vec() }
        })
    })
}

fn stayed(apart: &[Range<u64>], copies: &Copies, seen: &Seen, filled: &[Filled]) -> Result<Vec<u32>, Why> {
    let mut stayed = Vec::new();
    for part in apart {
        let number = seen.number_beside_the_camera(part).ok_or(Why::Apart)?;
        if filled.iter().any(|filled| (filled.from..filled.from + filled.len).contains(&(part.start as usize))) {
            continue;
        }
        if copies.may_go_beside(part) && !between::may_stay(number) {
            return Err(Why::Apart);
        }
        stayed.push(number);
    }
    Ok(stayed)
}

fn not_told_yet(told: &[u32], stayed: Vec<u32>) -> Vec<u32> {
    let mut told = told.to_vec();
    let is_new = |number: &u32| match told.iter().position(|told| told == number) {
        Some(n) => {
            told.swap_remove(n);
            false
        }
        None => true,
    };
    stayed.into_iter().filter(is_new).collect()
}

struct Read<'a> {
    tables: &'a [Table],
    copied: &'a [Block],
    told: &'a [Patch],
    over: [&'a [Patch]; 2],
    filled: &'a [Filled],
}

pub(crate) fn read_tables(asked: &[(u64, usize)], mut to: &mut [u8]) -> bool {
    asked.iter().enumerate().all(|(n, &(at, len))| {
        if let Some(&(next, _)) = asked.get(n + TABLES_AHEAD) {
            unsafe { _mm_prefetch::<_MM_HINT_T0>(next as *const i8) };
        }
        let (part, rest) = std::mem::take(&mut to).split_at_mut(len);
        to = rest;
        crate::memory::safe_copy::read(at as *const u8, part.as_mut_ptr(), len) || crate::host::read_title(at as *const u8, part)
    })
}

#[cfg(test)]
pub(crate) fn read_all_for_test(asked: &[(u64, usize)], to: &mut [u8]) -> bool {
    Read { tables: &[], copied: &[], told: &[], over: [&[]; 2], filled: &[] }.all(asked, to)
}

fn asks_for(at: usize, len: usize) {
    for line in (at & !(LINE - 1)..at + len.min(FIRST_LINES)).step_by(LINE) {
        unsafe { _mm_prefetch::<_MM_HINT_T0>(line as *const i8) };
    }
}

impl<'a> Read<'a> {
    fn all(&self, asked: &[(u64, usize)], to: &mut [u8]) -> bool {
        let (mut left, mut from) = (Vec::with_capacity(asked.len()), 0);
        for &(at, len) in asked {
            left.push((to[from..from + len].as_mut_ptr() as usize, at as usize, len));
            from += len;
        }
        spread::from_the_card(&mut left);
        let read = left.iter().enumerate().all(|(n, &(to, at, len))| {
            if let Some(&(_, next, len)) = left.get(n + PIECES_AHEAD) {
                asks_for(next, len);
            }
            let to = unsafe { std::slice::from_raw_parts_mut(to as *mut u8, len) };
            crate::host::read_title(at as *const u8, to)
        });
        from = 0;
        for &(at, len) in asked {
            let to = &mut to[from..from + len];
            if let Some(copy) = self.copy_of(at, len) {
                unsafe { copy.copy_to_nonoverlapping(to.as_mut_ptr(), len) };
            } else if read && reads::on() {
                reads::read(at, to);
            }
            [self.told].into_iter().chain(self.over).for_each(|laid| laid_over(laid, at, to));
            from += len;
        }
        read
    }

    fn copy_of(&self, at: u64, len: usize) -> Option<*const u8> {
        if self.filled.is_empty() || fed_heap::holds(at, len as u64) {
            return None;
        }
        let at = at as usize;
        let whole = |filled: &&Filled| filled.from <= at && at + len <= filled.from + filled.len;
        self.filled.iter().find(whole).map(|filled| (filled.to + (at - filled.from)) as *const u8)
    }

    fn image<T>(&self, of: impl FnOnce(&Image<'_>) -> T) -> T {
        self.image_from(&RefCell::default(), of)
    }

    fn image_from<T>(&self, kept: &RefCell<Kept>, of: impl FnOnce(&Image<'_>) -> T) -> T {
        let lends = |asked: &[(u64, usize)]| kept.borrow_mut().bytes(asked, |asked, to| self.all(asked, to));
        let lent = kept.borrow().lends();
        of(&Image {
            tables: self.tables,
            blocks: self.copied,
            read_tables: &read_tables,
            read_all: &|asked, to| kept.borrow_mut().reads(asked, to, |asked, to| self.all(asked, to)),
            lends: if lent { Some(&lends) } else { None },
        })
    }
}

impl From<between::Why> for Why {
    fn from(why: between::Why) -> Why {
        match why {
            between::Why::NoCamera => Why::NoCamera,
            between::Why::Cut => Why::Cut,
            between::Why::Stops => Why::Stops,
            between::Why::Unread => Why::Unread,
        }
    }
}

type LastTurned = [Option<(u32, CameraStep)>; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TurnedByHand {
    Not,
    By(CameraStep),
    Unknown,
}

impl TurnedByHand {
    fn of(last: &LastTurned, presented: Option<u32>) -> TurnedByHand {
        let mut last = last.iter().flatten();
        match presented {
            Some(image) => last.find(|turned| turned.0 == image).map_or(TurnedByHand::Not, |turned| TurnedByHand::By(turned.1)),
            None if last.next().is_none() => TurnedByHand::Not,
            None => TurnedByHand::Unknown,
        }
    }
}

pub(crate) fn title_turned_by() -> TurnedByHand {
    TurnedByHand::of(&lock(&TURNED), pace::presenting())
}

pub(crate) fn title_looked_at() -> Option<i64> {
    let image = pace::presenting().or_else(pace::shown)?;
    fresh::laid(image).map(|laid| laid.at).or_else(|| next_camera::chosen(image).map(|(at, _)| at))
}

pub(super) fn begins_anew() {
    *lock(&SLOWS) = Slows::NONE;
}

pub(super) fn another_title_image_begins() {
    let mut last = lock(&TURNED);
    *last = [None, last[0], last[1]];
}

impl Ahead {
    pub(super) fn begun() -> Ahead {
        let (before, came) = lock(&LAST).take().unzip();
        let stood = before.as_ref().and_then(Last::ahead) == Some(0.0);
        let (strode, (owed, under)) = (lock(&STRODE).take(), owed::begun());
        Ahead { before, came: came.unwrap_or_default(), strode, owed, under, stood, looked: reads::begun(), ..Ahead::default() }
    }

    #[cfg(test)]
    pub(super) fn owes_for_test(owes: [(u64, Vec<u8>); 2]) -> Ahead {
        let [fresh, owed] = owes.map(|(at, was)| (at, Bytes::from(was))).map(|(at, was)| vec![Patch { at, now: was.clone(), was }]);
        Ahead { fresh, owed, ..Ahead::default() }
    }

    pub(super) fn turned(&self) -> bool {
        !self.fresh.is_empty()
    }

    pub(super) fn owes(&self) -> bool {
        self.turned() || self.owes_bones()
    }

    pub(super) fn owes_bones(&self) -> bool {
        owed::some(&self.owed, &self.told)
    }

    pub(super) fn is_shown(&self) {
        if let Some((_, standing)) = &self.stands {
            *lock(&LAST) = Some((Last::Drawn(standing.drawn()), Came::Never));
        }
    }

    pub(super) fn back(&self, host: &Host, number: u64, title_waits: bool) -> [Option<ID3D12CommandList>; 2] {
        let turned = if title_waits { self.turned_back(host, number) } else { None };
        [turned, owed::goes_back(host, number, &self.goes_back(&self.fresh))]
    }

    pub(super) fn laid_by_the_hand(&self) -> &[Patch] {
        &self.fresh
    }

    fn turned_back(&self, host: &Host, number: u64) -> Option<ID3D12CommandList> {
        if !self.turned() {
            return None;
        }
        let mut copies = Copies::beside(beside_the_heap(&joined(&self.parts).ok()?));
        let was = Pieces::of(self.fresh.iter().map(as_posed), &mut copies, &mut Vec::new())?;
        let rays: Vec<Beside<'_>> = as_the_title_builds().into_iter().collect();
        let named = (number, "layer: the camera turned once more, back as the title left it");
        let back = was.copied(host, named, &rays, self.under.side).ok();
        SEEN_FROM_BESIDE.fetch_and(back.is_none(), Ordering::Relaxed);
        back
    }

    pub(super) fn takes(&mut self, number: u64, queue: usize, runs: &[&HostList]) -> Option<Added> {
        let (parts, filled, copied, mut grows_hair) = (self.parts.len(), self.filled.len(), self.copied.len(), false);
        for run in runs {
            let mut work = run.deferred();
            grows_hair |= work.grows_hair;
            self.lamps.takes(&work.lamps);
            self.parts.extend(Part::of(&mut work));
            self.looked.iter().for_each(|looked| reads::drawn_by(looked, number, &work.tables, &work.programs));
            self.filled.extend_from_slice(&work.filled);
            self.copied.extend_from_slice(&work.copied);
        }
        self.filled_in.push((number, self.filled.len()));
        if grows_hair {
            self.hair.grows();
        }
        if queue == GRAPHICS && held::on() && let Ok(seen) = joined(&self.parts[parts..]) {
            let mut as_sent = std::mem::take(&mut self.as_sent);
            as_sent.sees(&self.reads(&[]), &seen);
            self.as_sent = as_sent;
        }
        if queue == GRAPHICS && let Some(looked) = &self.looked && let Ok(seen) = joined(&self.parts[parts..]) {
            reads::as_they_are_sent(looked, &self.reads(&[]), &seen);
        }
        let weighs = self.parts[parts..].iter().map(Part::weighs).sum();
        let turned = queue == GRAPHICS && next_camera::may_be_turned_once_more() || SEEN_FROM_BESIDE.load(Ordering::Relaxed);
        let tells = self.before.is_some() || self.stands.is_some() || turned || !self.owed.is_empty();
        (queue == GRAPHICS && tells).then_some(Added { parts, filled, copied, grows_hair, weighs })
    }

    pub(super) fn reads_behind(&mut self, host: &Host, number: u64) -> Option<ID3D12CommandList> {
        self.as_sent.reads(host, number, self.under.side)
    }

    pub(super) fn sends(&mut self, host: &Host, number: u64, added: Added) {
        let said = self.tells(host, number, added);
        self.goes_with(host, number, said);
    }

    pub(super) fn tells(&mut self, host: &Host, number: u64, added: Added) -> Result<Option<Said>, Why> {
        let since = Instant::now();
        let said = self.told(host, number, added);
        self.telling += since.elapsed();
        said
    }

    fn has_the_rays_seen_from(&mut self, host: &Host, number: u64, beside: bool) {
        self.from_beside |= beside;
        let left = !self.from_beside && SEEN_FROM_BESIDE.load(Ordering::Relaxed);
        let back: Vec<Beside<'_>> = as_the_title_builds().filter(|_| left).into_iter().collect();
        if !back.is_empty() {
            let named = (number, "layer: the rays seen from the title's own eye again");
            match Pieces::default().copied(host, named, &back, self.under.side) {
                Ok(list) => {
                    unsafe { host.execute_lists_from(Origin::Small, GRAPHICS, &[Some(list)]) };
                    SEEN_FROM_BESIDE.store(false, Ordering::Relaxed);
                }
                Err(why) => super::left(why),
            }
        }
        if beside {
            SEEN_FROM_BESIDE.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn goes_with(&mut self, host: &Host, number: u64, said: Result<Option<Said>, Why>) {
        self.has_the_rays_seen_from(host, number, matches!(&said, Ok(Some(said)) if said.from_beside));
        match said {
            Ok(said) => {
                let gives_up = said.as_ref().and_then(|said| said.gives_up);
                said.into_iter().for_each(|said| said.goes(host, number));
                if let Some(why) = gives_up {
                    self.starts_again(why);
                    super::left(why);
                }
            }
            Err(Why::NoCamera) => {}
            Err(why) => {
                self.starts_again(why);
                super::left(why);
            }
        }
    }

    fn starts_again(&mut self, why: Why) {
        self.cut |= why == Why::Cut;
        (self.before, self.own) = (None, None);
    }

    fn told(&mut self, host: &Host, number: u64, Added { parts, filled, copied, grows_hair, .. }: Added) -> Result<Option<Said>, Why> {
        let _noting = reads::noting(self.looked.as_ref());
        let seen = joined(&self.parts[parts..])?;
        let told = self.told_of_the_one_before(&seen, copied);
        let turned = self.turned_by_the_hand(&seen, &told, (copied, filled));
        let hair = (told.is_ok() && !grows_hair).then(|| self.hair_since_the_one_between(&seen, copied)).flatten();
        let was_told = told.as_ref().is_ok_and(|told| !told.is_empty());
        let staying = seen.beside_and_staying();
        let (told, mut back) = match told {
            Ok(told) => {
                let (told, back) = owed::apart_from(told, &self.owed, owed::may_go);
                (Ok(told), back)
            }
            Err(why) => (Err(why), Vec::new()),
        };
        let [shut, open] = self.drawn_where_they_were_moved(&seen, [told.as_deref().unwrap_or_default(), &back]);
        let open: Vec<_> = open.iter().map(stays_as_put_back).collect();
        back.extend(shut);
        let some = !back.is_empty() || !open.is_empty();
        self.parts.truncate(parts);
        self.parts.push(Part::Read(seen));
        let (told, gives_up) = match told {
            Err(Why::NoCamera) if turned.is_some() || some => (open, None),
            Err(why) if some => (open, Some(why)),
            told => (joined_with(told?, open), None),
        };
        let pieces = match &turned {
            Some(Turned { patches, copies, .. }) => {
                let told = told.iter().flat_map(|patch| left_of(patch, &patch.now, patches));
                let all = patches.iter().map(|patch| (patch.at, &patch.now[..])).chain(told);
                Pieces::of(all, &mut copies.borrow_mut(), &mut Vec::new())
            }
            None => {
                let mut copies = Copies::default().and_staying(staying);
                Pieces::of(told.iter().map(|patch| (patch.at, &patch.now[..])), &mut copies, &mut Vec::new())
            }
        };
        let hair = hair.and_then(|hair| Some((hair.told(host, number)?, hair)));
        let seen_from = turned.as_ref().filter(|turned| turned.first).and_then(|turned| turned.standing.rays());
        let rays: Vec<Beside<'_>> = structures::told().zip(seen_from.as_ref()).map(|(to, from)| (to, &from[..])).into_iter().collect();
        let named = (number, "layer: the image in the middle told to the one after it");
        let copied = |pieces: Pieces| pieces.copied(host, named, &rays, self.under.side);
        let all = pieces.map(copied).transpose()?;
        let (nothing_else, from_beside) = (all.is_none(), all.is_some() && !rays.is_empty());
        let mut lists = SmallVec::new();
        if let Some((list, hair)) = hair {
            lists.push(list);
            self.hair.told.extend(hair.places());
        }
        lists.extend(all);
        self.told.extend(back.iter().map(stays_as_put_back));
        if nothing_else {
            self.was_told |= was_told && !back.is_empty();
            self.told.sort_unstable_by_key(|patch| patch.at);
            turned.into_iter().for_each(|turned| self.stands_as(turned));
            let says = !lists.is_empty() || !back.is_empty();
            return Ok(says.then(|| Said { lists, filled: Vec::new(), from_beside, gives_up, back }));
        }
        let here = &self.filled[filled..];
        let over = turned.iter().flat_map(|turned| filled_with(here, &turned.patches));
        let filled = filled_with(here, &told).chain(over).collect();
        self.was_told |= was_told;
        self.told.extend(told);
        self.told.sort_unstable_by_key(|patch| patch.at);
        turned.into_iter().for_each(|turned| self.stands_as(turned));
        Ok(Some(Said { lists, filled, from_beside, gives_up, back }))
    }

    fn hair_since_the_one_between(&self, seen: &Seen, copied: usize) -> Option<Strands> {
        if self.stood || self.own.is_none() || !self.hair.grown || !strands::tells() {
            return None;
        }
        let read = Read { tables: &[], copied: &self.copied[copied..], told: &self.told, over: [&[]; 2], filled: &[] };
        Strands::since_the_one_between(self.hair.yet_to_be_told(read.image(|image| between::grown(image, seen))))
    }

    fn told_of_the_one_before(&mut self, seen: &Seen, copied: usize) -> Result<Vec<Patch>, Why> {
        let Some(before) = &mut self.before else { return Ok(Vec::new()) };
        #[cfg(test)]
        if super::for_test("cut") && super::misses_for_test() {
            return Err(Why::Cut);
        }
        let first = self.own.is_none();
        let read = Read { tables: &[], copied: &self.copied[copied..], told: &self.told, over: [&[]; 2], filled: &[] };
        let patches = read.image(|image| after(image, seen, before, &mut self.own))?;
        if first && let Some(own) = &self.own {
            let off = own.off().filter(|_| !self.stood);
            off.into_iter().for_each(|off| lock(&STRAYED)[self.came as usize].by(off));
            super::next_camera::drawn(own);
        }
        let mut copies = Copies::default().and_staying(seen.beside_and_staying());
        let mut lies = |part: Range<u64>| copies.holding(&part).is_some() || copies.may_go_beside(&part);
        let whole = patches.iter().all(|patch| lies(patch.at..end(patch)));
        if whole { Ok(patches) } else { Err(Why::Apart) }
    }

    fn drawn_where_they_were_moved(&self, seen: &Seen, [told, back]: [&[Patch]; 2]) -> [Vec<Patch>; 2] {
        if !owed::some(&self.owed, &self.told) {
            return [Vec::new(), Vec::new()];
        }
        let drawn = self.reads(&[]).image(|image| between::bones_drawn_from(image, seen));
        owed::drawn_from(&self.owed, [&self.told, told, back], drawn, owed::may_go)
    }

    fn goes_back(&self, moved: &[Patch]) -> Vec<Patch> {
        owed::left(&self.owed, &self.told, moved)
    }

    fn as_the_title_sent_it(&self) -> Vec<Patch> {
        self.fresh.iter().map(back).collect()
    }

    fn reads_again<'a>(&'a self, told: &'a [Patch], as_it_was: &'a [Patch], (copied, filled): (usize, usize)) -> Read<'a> {
        Read { tables: &[], copied: &self.copied[copied..], told: &self.told, over: [told, as_it_was], filled: &self.filled[filled..] }
    }

    fn turned_by_the_hand(&mut self, seen: &Seen, told: &Result<Vec<Patch>, Why>, from: (usize, usize)) -> Option<Turned> {
        match told {
            Ok(told) => self.turned_once_more(seen, told, from),
            Err(Why::NoCamera) => self.turned_once_more(seen, &[], from),
            Err(_) => {
                next_camera::a_list_was_refused();
                None
            }
        }
    }

    #[cfg(test)]
    pub(super) fn is_turned_for_test(&mut self, why: Why) -> bool {
        let (seen, _memory) = between::a_body_that_walks();
        self.turned_by_the_hand(&seen, &Err(why), (0, 0)).is_some()
    }

    fn turned_once_more(&mut self, seen: &Seen, told: &[Patch], (copied, filled): (usize, usize)) -> Option<Turned> {
        let (next, known) = match self.stands.take() {
            Some((next, standing)) => (next, Some(standing)),
            None => (next_camera::turned_once_more()?, None),
        };
        if next.by_hand.half_way == [0.0; 2] {
            fresh::is_laid();
            return None;
        }
        let first = known.is_none();
        let as_it_was = self.as_the_title_sent_it();
        let read = self.reads_again(told, &as_it_was, (copied, filled));
        let turned = read.image(|image| between::stands(image, seen, known, self.own.as_ref(), &next));
        let turned = turned.map_err(Why::from).and_then(|(patches, standing)| {
            let (mut apart, mut copies) = (Vec::new(), Copies::beside(beside_the_heap(seen)).and_staying(seen.beside_and_staying()));
            Pieces::of(patches.iter().map(|patch| (patch.at, &patch.now[..])), &mut copies, &mut apart);
            stayed(&apart, &copies, seen, &self.filled)?;
            copies.go_up_again();
            Ok(Turned { next, patches, standing, copies: RefCell::new(copies), first })
        });
        match turned {
            Ok(turned) => Some(turned),
            Err(Why::NoCamera) if first => None,
            Err(why) => {
                next_camera::a_list_was_refused();
                if !first || why != Why::Cut {
                    fresh::rests();
                }
                None
            }
        }
    }

    fn stands_as(&mut self, Turned { next, patches, standing, first, .. }: Turned) {
        if first && let Some(image) = fresh::is_laid() {
            lock(&TURNED)[0] = Some((image, standing.camera_step()));
        }
        let known = std::mem::take(&mut self.fresh);
        let parts = |patch: &Patch| {
            let was = left_of(patch, &patch.was, &known);
            let now = left_of(patch, &patch.now, &known);
            was.into_iter().zip(now).map(|((at, was), (_, now))| Patch { at, was: was.into(), now: now.into() }).collect::<Vec<_>>()
        };
        let new: Vec<Patch> = patches.iter().flat_map(parts).collect();
        self.fresh = known;
        self.fresh.extend(new);
        self.fresh.sort_unstable_by_key(|patch| patch.at);
        self.stands = Some((next, standing));
    }

    fn each_filled(&self) -> impl Iterator<Item = (u64, &[Filled])> {
        let from = std::iter::once(0).chain(self.filled_in.iter().map(|&(_, to)| to));
        self.filled_in.iter().zip(from).map(|(&(of, to), from)| (of, &self.filled[from..to]))
    }

    pub(super) fn leads_from_one(&self) -> bool {
        !self.stood && (self.own.is_some() || self.was_told)
    }

    fn since(&self) -> f32 {
        if self.leads_from_one() { HALF } else { 1.0 }
    }

    pub(super) fn share(&self, by: f32) -> f32 {
        by / (self.since() + by)
    }

    pub(super) fn moved(&self, by: f32) -> Result<Moved, Why> {
        let (since, seen) = (Instant::now(), joined(&self.parts));
        if self.cut {
            let known = (self.own.as_ref(), self.strode.as_ref());
            *lock(&STRODE) = seen.ok().and_then(|seen| self.reads(&[]).image(|image| between::strode(image, &seen, known)));
            return Err(Why::Cut);
        }
        let seen = seen?;
        if !self.told.is_empty() {
            count(NEXT, found(&self.told, self.telling));
        }
        let mut slows = lock(&SLOWS);
        let slows = slowing().then(|| slows.after_a_step(pace::longer_than_the_step_before()));
        let known = next_camera::known().map(|next| (Asked::AtOnce, next));
        let next = known.or_else(|| next_camera::foreseen().map(|next| (Asked::Foreseen, next)));
        let asked = next.map_or(Asked::NotYet, |(asked, _)| asked);
        let awaits_its_body = known.is_some_and(|(_, aim)| next_body::is_to_come(&aim.next));
        let moved = self.goes_on(since, &mut (seen, Kept::wanted()), by, slows, next.map(|(_, next)| next))?;
        let awaits_its_body = awaits_its_body && moved.may_be_posed_again() || known.is_some() && moved.awaits_its_cloth();
        let awaits_the_hand = asked == Asked::AtOnce && moved.towards.is_some() && fresh::waits_for_the_hand();
        let moved = Moved { next: asked, awaits_its_body, awaits_the_hand, ..moved };
        if !moved.may_follow_the_next() && moved.is_left_out() {
            return Err(Why::Cut);
        }
        Ok(moved)
    }

    pub(super) fn goes_to_the_next(&self, moved: &mut Moved, by: f32, (when, card_is_free): (When, bool)) -> Again {
        let by_its_hand = moved.awaits_the_hand && !moved.awaits_its_body;
        if by_its_hand {
            if when == When::BeforeTheLast {
                return Again::Not;
            }
            moved.awaits_the_hand = false;
            if when != When::TheLast || card_is_free || !fresh::hand_went_elsewhere() {
                return Again::Not;
            }
        } else if !moved.may_go_elsewhere() {
            return Again::Not;
        }
        let as_placed = fresh::between_as_placed();
        let known = match moved.towards.as_ref().filter(|_| moved.awaits_its_body) {
            Some(placed) => next_camera::still_known(&placed.next),
            None => next_camera::known(),
        };
        let may_look_again = when == When::BeforeTheLast || when == When::Now && !card_is_free;
        let its_cloth = |moved: &Moved| may_look_again && moved.awaits_its_cloth();
        let body_is_to_come = known.is_some_and(|aim| next_body::is_to_come(&aim.next));
        let is_to_come = body_is_to_come || moved.awaits_its_body && known.is_some() && its_cloth(moved);
        let its_body_came = moved.awaits_its_body && !is_to_come;
        moved.awaits_its_body &= is_to_come;
        let (asked, next) = match known {
            Some(next) if moved.next == Asked::AtOnce => (Asked::AtOnce, next),
            Some(next) => (Asked::Late, next),
            None if by_its_hand => return Again::Not,
            None => match next_camera::foreseen_by(when == When::TheLast, card_is_free) {
                Some(next) => (Asked::Foreseen, next),
                None => return Again::Not,
            },
        };
        let before = std::mem::replace(&mut moved.next, asked);
        if moved.goes_to(&next.next) {
            fresh::between_stays_as_placed(as_placed);
            let gains = its_body_came && moved.gains_from_a_pose();
            return if gains && self.poses_its_body(moved, &next.next) { Again::Body } else { Again::Not };
        }
        let mut known = (std::mem::take(&mut moved.seen), std::mem::take(&mut moved.kept).again());
        let again = self.goes_on(Instant::now(), &mut known, by, None, Some(next));
        let is_followed = again.as_ref().is_ok_and(|again| again.drawn.goes().towards_the_next().is_some());
        if !is_followed && !again.as_ref().is_ok_and(Moved::guesses) {
            fresh::between_stays_as_placed(as_placed);
        }
        match again {
            Ok(again) if is_followed => {
                let spent = moved.found[TIME];
                let awaits_its_body = body_is_to_come && again.may_be_posed_again() || its_cloth(&again);
                let may_wait = asked != Asked::Foreseen && when == When::BeforeTheLast;
                let awaits_the_hand = may_wait && fresh::waits_for_the_hand();
                *moved = Moved { next: asked, awaits_its_body, awaits_the_hand, ..again };
                moved.found[TIME] += spent;
                Again::Whole
            }
            Ok(again) => {
                if again.guesses() {
                    moved.drawn = again.drawn;
                }
                (moved.seen, moved.kept) = (again.seen, again.kept);
                moved.next = if asked == Asked::Late && !by_its_hand { Asked::Refused } else { before };
                Again::Not
            }
            Err(_) => {
                moved.seen = known.0;
                Again::Not
            }
        }
    }

    fn poses_its_body(&self, moved: &mut Moved, next: &Next) -> bool {
        let _noting = reads::noting(self.looked.as_ref());
        let since = Instant::now();
        let (Some(body), seen) = (next_body::known(next), &moved.seen) else { return false };
        let as_it_was: Vec<Patch> = self.fresh.iter().map(back).collect();
        let read = self.reads(&as_it_was);
        let again = moved.drawn.drawn_mut().and_then(|drawn| {
            let patches = read.image(|image| {
                let patches = between::posed_again(image, seen, drawn, self.own.as_ref(), (next, &body))?;
                Some(super::lamps::posed_again(image, seen, drawn, patches))
            })?;
            let grown = read.image(|image| drawn.grown(image, seen));
            Some((patches, Strands::of(grown, self.since(), &self.hair.told), drawn.rays()))
        });
        let Some((patches, strands, rays)) = again else { return false };
        let looks = self.lamps.looks_at_what_goes_on();
        let goings = looks.then(|| read.image(|image| moved.drawn.goings(image, seen, &[&patches]))).flatten();
        let (mut apart, mut copies) = (Vec::new(), Copies::beside(beside_the_heap(seen)).and_staying(seen.beside_and_staying()));
        let is_his = |&(at, was): &(u64, &[u8])| !within(&patches, at, at + was.len() as u64).is_empty();
        let others = places_of_others(seen);
        let was = Pieces::of(as_the_title_left_them(&patches, &self.told, &others).filter(is_his), &mut copies, &mut apart);
        let now = Pieces::of(patches.iter().map(|patch| (patch.at, &patch.now[..])), &mut copies, &mut apart);
        copies.go_up_again();
        let filled = self.each_filled().flat_map(|(of, filled)| filled_with(filled, &patches).map(move |put| (of, put)));
        moved.filled.extend(filled);
        moved.lamps &= self.lamps.kept(&[&patches], goings.as_ref());
        (moved.posed, moved.strands, moved.rays) = ([now, was], strands, rays);
        moved.found[TIME] += since.elapsed().as_micros() as u64;
        true
    }

    pub(super) fn dresses(&self, moved: &mut Moved, (host, number): (&Host, u64)) -> Result<Option<ID3D12CommandList>, Why> {
        let Some(drawn) = moved.drawn.drawn().filter(|drawn| drawn.owes_its_cloth()) else { return Ok(None) };
        let _noting = reads::noting(self.looked.as_ref());
        let as_it_was: Vec<Patch> = self.fresh.iter().map(back).collect();
        let (patches, seen) = (self.reads(&as_it_was).image(|image| drawn.dresses(image)), &moved.seen);
        let mut copies = Copies::beside(beside_the_heap(seen)).and_staying(seen.beside_and_staying());
        let mut apart = Vec::new();
        let now = Pieces::of(patches.iter().map(|patch| (patch.at, &patch.now[..])), &mut copies, &mut apart);
        moved.stayed.extend(not_told_yet(&moved.stayed, stayed(&apart, &copies, seen, &self.filled)?));
        copies.go_up_again();
        let filled = self.each_filled().flat_map(|(of, filled)| filled_with(filled, &patches).map(move |put| (of, put)));
        moved.filled.extend(filled);
        let list = |now: Pieces| now.copied(host, (number, "layer: the clothes, for the image in the middle"), &[], moved.under.side);
        now.map(list).transpose()
    }

    fn reads<'a>(&'a self, as_it_was: &'a [Patch]) -> Read<'a> {
        Read { tables: &[], copied: &self.copied, told: &self.told, over: [as_it_was, &[]], filled: &self.filled }
    }

    fn goes_on(
        &self, since: Instant, (looked_at, kept): &mut (Seen, Kept), by: f32, slows: Option<&mut Slows>, next: Option<Aim>,
    ) -> Result<Moved, Why> {
        let _noting = reads::noting(self.looked.as_ref());
        let as_it_was: Vec<Patch> = self.fresh.iter().map(back).collect();
        let read = self.reads(&as_it_was);
        let (seen, kept) = (&*looked_at, RefCell::new(std::mem::take(kept)));
        let body = next.as_ref().filter(|aim| aim.hand.is_none()).and_then(|aim| next_body::known(&aim.next));
        let to = next.as_ref().map(|aim| (&aim.next, body.as_ref()));
        let begun = owed::begins();
        let known = (self.own.as_ref(), self.strode.as_ref());
        let goes = |image: &Image<'_>| further_on(image, seen, by, self.since(), known, slows, to);
        let posed = read.image_from(&kept, goes);
        *lock(&STRODE) = match &posed {
            Ok((_, drawn)) => drawn.strode(),
            Err(_) => read.image_from(&kept, |image| between::strode(image, seen, known)),
        };
        let (mut patches, drawn) = posed?;
        let turned = self.turned();
        if turned {
            taken_back(&self.fresh, &mut patches);
        }
        let beside = Copies::beside(beside_the_heap(seen));
        let (mut apart, mut copies) = (Vec::new(), beside.and_staying(seen.beside_and_staying()));
        let others = places_of_others(seen);
        let left_there = |patch: &&Patch| !patch.stays() && is_of_another(patch, &others);
        LEFT_THERE.fetch_add(self.told.iter().chain(&patches).filter(left_there).count() as u64, Ordering::Relaxed);
        let owed = self.goes_back(&patches);
        let was = Pieces::of(as_the_title_left_them(&patches, &self.told, &others), &mut copies, &mut apart);
        apart.clear();
        let now = Pieces::of(patches.iter().map(|patch| (patch.at, &patch.now[..])), &mut copies, &mut apart);
        let stayed = stayed(&apart, &copies, seen, &self.filled)?;
        copies.go_up_again();
        let beside = now.as_ref().map_or(0, Pieces::beside_the_heap) as u64;
        let filled = if room::nothing_twice() {
            let laid = &Laid::of(&patches);
            let within = move |from, to| laid.within(from, to);
            self.each_filled().flat_map(|(of, filled)| filled_among(filled, within).map(move |put| (of, put))).collect()
        } else {
            self.each_filled().flat_map(|(of, filled)| filled_with(filled, &patches).map(move |put| (of, put))).collect()
        };
        let grown = |drawn: &Drawn| {
            let grown = read.image_from(&kept, |image| drawn.grown(image, seen));
            Strands::of(grown, self.since(), &self.hair.told)
        };
        let strands = drawn.drawn().and_then(grown);
        let rays = drawn.rays();
        let towards = next.filter(|_| drawn.goes().towards_the_next().is_some());
        let found = found(&patches, since.elapsed());
        let watched = watched::on().then(|| reads::apart(|| Watched::begun(&read, seen, &patches))).flatten();
        let strode = drawn.strode();
        let under = Under::of(begun, strode.as_ref());
        let of_held = || Held::begun(&read, seen, (strode.as_ref(), under.side), &self.as_sent);
        let held = held::on().then(|| reads::apart(of_held)).flatten();
        let looks = self.lamps.looks_at_what_goes_on();
        let goings = |image: &Image<'_>| drawn.goings(image, seen, &[&patches, &self.fresh]);
        let goings = looks.then(|| read.image_from(&kept, goings)).flatten();
        let (next, kept) = (Asked::NotYet, kept.into_inner());
        let lamps = self.lamps.kept(&[&patches, &self.fresh], goings.as_ref());
        let moved = Moved {
            drawn,
            seen: std::mem::take(looked_at),
            stayed,
            beside,
            kept,
            turned,
            next,
            awaits_its_body: false,
            awaits_the_hand: false,
            towards,
            found,
            now,
            was,
            rays,
            carried: None,
            filled,
            strands,
            posed: [None, None],
            watched,
            held,
            looked: self.looked.clone(),
            lamps,
            owed,
            under,
        };
        let carried = self.carried(&moved, by);
        Ok(Moved { carried, ..moved })
    }

    pub(super) fn judges_the_lamps(&mut self, stored: &[Stored]) {
        self.lamps.judge(stored);
    }

    pub(super) fn counts_the_lamps(&self, kept: u64) {
        self.lamps.count(kept);
    }

    fn carried(&self, moved: &Moved, by: f32) -> Option<Vec<u8>> {
        let sight = moved.camera().sight.filter(|_| still::carries_over())?;
        Some(carried::told(&sight, self.share(moved.ahead().unwrap_or(by))))
    }
}

impl Moved {
    pub(super) fn lamps_kept(&self) -> u64 {
        self.lamps
    }

    pub(super) fn widest_step(&self) -> f64 {
        match &self.drawn {
            Last::Drawn(drawn) => drawn.widest_step(),
            #[cfg(test)]
            Last::ForTest => WIDEST_STEP_FOR_TEST.get().copied().unwrap_or(0.0),
        }
    }

    pub(super) fn bodies_go_on(&self) -> bool {
        match &self.drawn {
            Last::Drawn(drawn) => drawn.bodies_go_on(),
            #[cfg(test)]
            Last::ForTest => BODIES_GO_ON_FOR_TEST.get().is_some(),
        }
    }

    pub(super) fn camera(&self) -> CameraStep {
        match &self.drawn {
            Last::Drawn(drawn) => drawn.camera_step(),
            #[cfg(test)]
            Last::ForTest => CAMERA_FOR_TEST.get().map_or(CameraStep::NONE, |camera| camera()),
        }
    }

    pub(super) fn ahead(&self) -> Option<f32> {
        self.drawn.ahead()
    }

    pub(super) fn hand(&self, by: f32) -> Hand {
        hand::half_way(self.towards.and_then(|aim| aim.hand), self.drawn.goes(), self.ahead().unwrap_or(by))
    }

    pub(super) fn carries_over(&self) -> bool {
        self.carried.is_some()
    }

    pub(super) fn lists(&self, host: &Host, number: u64) -> Result<[Option<ID3D12CommandList>; 4], Why> {
        let copied = |pieces: Option<&Pieces>, name, besides: &[Beside<'_>]| {
            pieces.map(|pieces| pieces.copied(host, (number, name), besides, self.under.side)).transpose()
        };
        let rays = structures::told();
        let told = |carried| [&light::PASSES, &fog::PASSES, &panes::PASSES, &far::PASSES].map(|passes| Some((passes.told_to()?, carried)));
        let carried: Vec<Beside<'_>> = self.carried.as_deref().map(told).into_iter().flatten().flatten().collect();
        let none = Pieces::default();
        let now = self.now.as_ref().or((!carried.is_empty()).then_some(&none));
        let besides: Vec<Beside<'_>> = rays.map(|to| (to, &self.rays[..])).into_iter().chain(carried).collect();
        let now = copied(now, "layer: what moves, half a step on, for the image in the middle", &besides)?;
        let back: Vec<Beside<'_>> = as_the_title_builds().into_iter().collect();
        let was = copied(self.was.as_ref(), "layer: what moved, back as the title left it", &back)?;
        SEEN_FROM_BESIDE.fetch_and(was.is_none(), Ordering::Relaxed);
        let [grown, back] = self.grown(host, number)?;
        Ok([now, was, grown, back])
    }

    pub(super) fn bones_back(&self, host: &Host, number: u64) -> Option<ID3D12CommandList> {
        owed::goes_back(host, number, &self.owed)
    }

    fn grown(&self, host: &Host, number: u64) -> Result<[Option<ID3D12CommandList>; 2], Why> {
        Ok(self.strands.as_ref().map(|strands| strands.lists(host, number)).transpose()?.unwrap_or_default())
    }

    pub(super) fn lists_of_its_body(&self, host: &Host, number: u64) -> Result<[Option<ID3D12CommandList>; 4], Why> {
        let rays: Vec<Beside<'_>> = structures::told().map(|to| (to, &self.rays[..])).into_iter().collect();
        let copied = |pieces: &Option<Pieces>, name, besides: &[Beside<'_>]| {
            pieces.as_ref().map(|pieces| pieces.copied(host, (number, name), besides, self.under.side)).transpose()
        };
        let [now, was] = &self.posed;
        let now = copied(now, "layer: the player's pose, for the image in the middle", &rays)?;
        let was = copied(was, "layer: what the player holds, back as the title left it", &[])?;
        let [grown, back] = self.grown(host, number)?;
        Ok([now, was, grown, back])
    }

    pub(super) fn awaits(&self) -> Awaits {
        if self.awaits_its_body {
            return Awaits::Pose;
        }
        if self.awaits_the_hand {
            return Awaits::Hand;
        }
        if !self.may_follow_the_next() {
            return Awaits::Nothing;
        }
        Awaits::Camera { or_goes_without: next_camera::foresees() || self.next != Asked::NotYet }
    }

    pub(super) fn may_follow_the_next(&self) -> bool {
        self.may_go_elsewhere() && next_camera::wanted()
    }

    fn only_guesses(&self) -> bool {
        is_lost_behind_the_hand(self.turned, self.drawn.goes()) || self.guesses()
    }

    fn guesses(&self) -> bool {
        match &self.drawn {
            Last::Drawn(drawn) => drawn.only_guesses(),
            #[cfg(test)]
            Last::ForTest => ONLY_GUESSES_FOR_TEST.get().is_some(),
        }
    }

    fn may_be_posed_again(&self) -> bool {
        self.drawn.drawn().is_some_and(Drawn::may_be_posed_again)
    }

    fn awaits_its_cloth(&self) -> bool {
        self.drawn.drawn().is_some_and(Drawn::awaits_its_cloth)
    }

    fn gains_from_a_pose(&self) -> bool {
        self.drawn.drawn().is_none_or(Drawn::gains_from_a_pose)
    }

    pub(super) fn is_left_out(&self) -> bool {
        let is_left_out = self.only_guesses();
        if let Some(as_the_title_left_it) = self.drawn.once_left_out().filter(|_| is_left_out) {
            LEAPT.fetch_add(1, Ordering::Relaxed);
            lock(&LAST).get_or_insert((as_the_title_left_it, Came::Never));
        }
        is_left_out
    }

    fn may_go_elsewhere(&self) -> bool {
        matches!(self.next, Asked::NotYet | Asked::Foreseen) || self.awaits_its_body
    }

    fn goes_to(&self, next: &Next) -> bool {
        let by_hand = |towards: &Next| (0..2).map(|n| (towards.by_hand.half_way[n] - next.by_hand.half_way[n]).abs()).sum::<f64>();
        self.towards.is_some_and(|Aim { next: towards, .. }| towards.next.apart(&next.next) + by_hand(&towards) <= ALIKE_TO)
    }

    pub(super) fn looks_at_what_the_card_holds(&mut self, host: &Host, number: u64) -> Option<ID3D12CommandList> {
        self.held.as_mut().and_then(|held| held.looks(host, number))
    }

    pub(super) fn learns_its_cloth(&self) {
        self.drawn.drawn().into_iter().for_each(Drawn::learns_its_cloth);
    }

    pub(super) fn goes(&mut self) {
        self.watched.iter_mut().for_each(Watched::goes);
        reads::goes(self.looked.as_ref());
    }

    pub(super) fn is_over_at(&mut self, ends: u64, was_drawn: bool) {
        self.watched.take().into_iter().for_each(|watched| watched.until(ends));
        reads::until(self.looked.take().filter(|_| was_drawn), ends);
        self.held.take().into_iter().for_each(|held| held.until(ends, was_drawn));
    }

    pub(super) fn fill(&self, of: Option<u64>) {
        self.filled.iter().filter(|(number, _)| of.is_none_or(|of| of == *number)).for_each(|(_, put)| put.put());
    }
}

#[cfg(test)]
mod recorded;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::between::{ByHand, Stance};

    const STANCE: Stance = Stance { turn: [[0.0; 3]; 3], place: [0.0; 3] };

    #[test]
    fn what_stays_as_the_image_leaves_is_told_once() {
        assert_eq!(not_told_yet(&[], vec![595, 595]), [595, 595]);
        assert_eq!(not_told_yet(&[595, 7], vec![595, 595]), [595], "one was told of at the first look");
        assert!(not_told_yet(&[7, 595, 595], vec![595, 595]).is_empty());
    }

    #[test]
    fn an_image_the_hand_turned_in_its_first_lists_stays_turned_in_the_next_ones() {
        assert!(!fresh::fresh_camera_on(), "the switch is off, or the last image in the middle is too old");
        let next = Next { drawn: STANCE, next: STANCE, scales: None, by_hand: ByHand::NONE, lasts: 1.0 };
        let mut turned = Ahead { stands: Some((next, Standing::for_test())), ..Ahead::default() };
        assert!(turned.takes(2, GRAPHICS, &[]).is_some());
        assert!(Ahead::default().takes(2, GRAPHICS, &[]).is_none(), "nothing turned it");
    }

    #[test]
    fn the_turn_told_is_that_of_the_image_presented_even_once_the_next_one_has_begun() {
        let step = |by: f64| CameraStep { by: [by, 0.0, 0.0], ..CameraStep::NONE };
        let last = [Some((8, step(8.0))), None, Some((6, step(6.0)))];
        let of = |presented| TurnedByHand::of(&last, presented);
        assert_eq!([Some(8), Some(6)].map(of), [8.0, 6.0].map(|by| TurnedByHand::By(step(by))));
        assert_eq!(of(Some(7)), TurnedByHand::Not, "the mouse stood back in this one");
        assert_eq!(of(None), TurnedByHand::Unknown);
        assert_eq!(TurnedByHand::of(&[None; 3], None), TurnedByHand::Not, "none was turned lately");
    }

    fn patch(at: u64, was: &[u8], now: &[u8]) -> Patch {
        Patch { at, was: was.into(), now: now.into() }
    }

    #[test]
    fn an_image_that_goes_towards_the_next_camera_is_kept_after_one_the_hand_turned() {
        let short = Goes::ShortOfTheNext { part: 0.4, left: 2.0 };
        let each = [Goes::ToTheNext, short, Goes::AsItWent, Goes::LessFar];
        assert_eq!(each.map(|goes| is_lost_behind_the_hand(true, goes)), [false, false, true, true]);
        assert_eq!(each.map(|goes| is_lost_behind_the_hand(false, goes)), [false; 4]);
    }

    #[test]
    fn the_image_after_one_left_out_for_a_leap_is_still_held_against_the_title_own() {
        let left_out = |leaps: bool| Last::Drawn(Drawn::for_test(leaps)).once_left_out();
        assert_eq!(left_out(true).and_then(|last| last.ahead()), Some(0.0), "nothing was shown half a step on");
        assert!(left_out(false).is_none());
    }

    #[test]
    fn how_far_an_image_was_off_is_told_by_what_was_known_of_the_next_camera() {
        let each = [Asked::AtOnce, Asked::Late, Asked::NotYet, Asked::Foreseen];
        assert_eq!(each.map(|next| Came::of(Goes::ToTheNext, next)), [Came::Ahead, Came::Late, Came::Never, Came::Foreseen]);
        let short = Goes::ShortOfTheNext { part: 0.4, left: 2.0 };
        assert_eq!(each.map(|next| Came::of(short, next)), [Came::Ahead, Came::Late, Came::Never, Came::Foreseen]);
        for goes in [Goes::AsItWent, Goes::LessFar] {
            assert_eq!(each.map(|next| Came::of(goes, next)), [Came::Never; 4], "the one chosen was left aside");
        }
        let mut all = [Strayed::NONE; 4];
        let off = |metres: f64, degrees: f64| [Off { metres, degrees }, Off { metres: 0.04, degrees: 2.0 }];
        for (came, off) in [(Came::Ahead, off(0.0, 0.0)), (Came::Never, off(0.02, 1.0)), (Came::Never, off(0.04, 2.0))] {
            all[came as usize].by(off);
        }
        assert_eq!(
            Strayed::all_said(all),
            "2.0 cm and 1.000 degrees from where the camera was half way to the next image (4.0 and 2.000 by half of its last \
             step), over 3 images: 1 0.000 degrees off with the next camera known ahead, 0 0.000 degrees off with one that came \
             as they waited, 2 1.500 degrees off without it"
        );
        all[Came::Foreseen as usize].by(off(0.0, 0.05));
        assert!(Strayed::all_said(all).ends_with(", 2 1.500 degrees off without it, 1 0.050 degrees off where the mouse turned it"));
    }

    #[test]
    fn what_was_told_is_read_over_what_the_title_wrote() {
        let told = [patch(10, &[0; 4], &[1, 2, 3, 4]), patch(20, &[0; 2], &[5, 6])];
        let read = |at: u64, len: usize| {
            let mut bytes = vec![9; len];
            laid_over(&told, at, &mut bytes);
            bytes
        };
        assert_eq!(read(8, 4), [9, 9, 1, 2]);
        assert_eq!(read(11, 2), [2, 3]);
        assert_eq!(read(12, 9), [3, 4, 9, 9, 9, 9, 9, 9, 5]);
        assert_eq!(read(14, 6), [9; 6]);
        assert_eq!(read(21, 3), [6, 9, 9]);
    }

    #[test]
    fn what_moved_goes_back_as_the_title_left_it() {
        let told = [patch(10, &[1, 2, 3, 4], &[21, 22, 23, 24]), patch(40, &[7], &[27])];
        let moved = [patch(6, &[5, 6, 7, 8, 21, 22], &[0; 6]), patch(13, &[24, 9], &[0; 2]), patch(30, &[3, 3], &[0; 2])];
        let mut left: Vec<_> = as_the_title_left_them(&moved, &told, &[]).map(|(at, bytes)| (at, bytes.to_vec())).collect();
        left.sort();
        let wanted = [(6, vec![5, 6, 7, 8]), (10, vec![1, 2, 3, 4]), (14, vec![9]), (30, vec![3, 3]), (40, vec![7])];
        assert_eq!(left, wanted);
    }

    #[test]
    fn what_another_image_is_written_over_is_not_put_back_there() {
        let told = [patch(10, &[1, 2], &[21, 22]), patch(70, &[5, 6], &[25, 26])];
        let moved = [patch(12, &[3, 4], &[23, 24]), patch(80, &[7, 8], &[27, 28])];
        let on_the_card = |others: &[Range<u64>]| {
            let mut card: Vec<u8> = (100..200).collect();
            for (at, bytes) in as_the_title_left_them(&moved, &told, others) {
                card[at as usize..][..bytes.len()].copy_from_slice(bytes);
            }
            [&card[10..14], &card[70..72], &card[80..82]].concat()
        };
        assert_eq!(on_the_card(&[]), [1, 2, 3, 4, 5, 6, 7, 8], "what the title wrote there for a later image is lost");
        assert_eq!(on_the_card(&[0..64]), [110, 111, 112, 113, 5, 6, 7, 8]);
    }

    #[test]
    fn what_the_first_image_turned_goes_back_where_the_second_does_not_turn_it() {
        let first = [patch(10, &[1, 2, 3, 4], &[11, 12, 13, 14]), patch(40, &[7, 8], &[17, 18])];
        let mut moved = vec![patch(8, &[0, 0, 1, 2], &[5; 4]), patch(30, &[9], &[19])];
        taken_back(&first, &mut moved);
        let on_the_card = |at: u64| {
            let mut byte = [0xFF];
            laid_over(&first, at, &mut byte);
            laid_over(&moved, at, &mut byte);
            byte[0]
        };
        assert_eq!([8, 9, 10, 11, 12, 13, 30, 40, 41].map(on_the_card), [5, 5, 5, 5, 3, 4, 19, 7, 8]);
        let mut left: Vec<_> = as_the_title_left_them(&moved, &[], &[]).map(|(at, bytes)| (at, bytes.to_vec())).collect();
        left.sort();
        assert_eq!(left, [(8, vec![0, 0, 1, 2]), (12, vec![3, 4]), (30, vec![9]), (40, vec![7, 8])]);
    }

    #[test]
    fn a_block_outside_the_heap_is_read_as_the_image_read_it() {
        let (title, copy) = ([1u8, 2, 3, 4, 5, 6, 7, 8], [21u8, 22, 23, 24, 25, 26, 27, 28]);
        let at = title.as_ptr() as usize;
        let filled = [Filled { from: at + 2, to: copy.as_ptr() as usize + 2, len: 4 }];
        let read = |filled: &[Filled], told: &[Patch], from: usize, len: usize| {
            let mut bytes = vec![0; len];
            assert!(Read { tables: &[], copied: &[], told, over: [&[]; 2], filled }.all(&[((at + from) as u64, len)], &mut bytes));
            bytes
        };
        assert_eq!(read(&[], &[], 2, 4), [3, 4, 5, 6]);
        assert_eq!(read(&filled, &[], 2, 4), [23, 24, 25, 26]);
        assert_eq!(read(&filled, &[], 3, 2), [24, 25]);
        assert_eq!(read(&filled, &[], 1, 4), [2, 3, 4, 5], "only a part of it was copied");
        assert_eq!(read(&filled, &[patch((at + 3) as u64, &[0], &[99])], 2, 4), [23, 99, 25, 26]);
    }

    #[test]
    fn what_a_list_before_turned_is_read_as_the_title_sent_it_whether_the_card_has_drawn_it_or_not() {
        let (sent, turned) = ([1u8, 2, 3, 4, 5, 6, 7, 8], [1u8, 2, 13, 14, 5, 6, 7, 8]);
        for card in [sent, turned] {
            let at = card.as_ptr() as u64;
            let ahead = Ahead { fresh: vec![patch(at + 2, &[3, 4], &[13, 14])], ..Ahead::default() };
            let (as_it_was, mut bytes) = (ahead.as_the_title_sent_it(), [0; 8]);
            assert!(ahead.reads_again(&[], &as_it_was, (0, 0)).all(&[(at, 8)], &mut bytes));
            assert_eq!(bytes, sent);
        }
    }

    #[test]
    fn what_the_next_image_reads_as_it_was_drawn_is_not_put_back() {
        let moved = [patch(6, &[5, 6], &[0; 2]), patch(20, &[], &[7; 4]), patch(30, &[3, 3], &[0; 2])];
        let told = [patch(2, &[8], &[0]), patch(50, &[], &[4; 4])];
        let left: Vec<_> = as_the_title_left_them(&moved, &told, &[]).map(|(at, bytes)| (at, bytes.to_vec())).collect();
        assert_eq!(left, [(2, vec![8]), (6, vec![5, 6]), (30, vec![3, 3])]);
        let mut read = [9; 6];
        laid_over(&moved, 19, &mut read);
        assert_eq!(read, [9, 7, 7, 7, 7, 9]);
    }

    #[test]
    fn nothing_goes_on_from_one_shot_into_another() {
        for (why, refused) in [(Why::Cut, true), (Why::Unread, false)] {
            let mut ahead = Ahead::default();
            ahead.starts_again(why);
            let moved = ahead.moved(0.5);
            assert_eq!(moved.err().is_some_and(|why| why == Why::Cut), refused, "after {why:?}");
        }
        let (seen, _memory) = between::a_body_that_walks();
        let mut ahead = Ahead { parts: vec![Part::Read(seen)], ..Ahead::default() };
        ahead.starts_again(Why::Cut);
        assert!(ahead.moved(0.5).is_err_and(|why| why == Why::Cut));
        let strode = lock(&STRODE).take();
        assert!(strode.is_some_and(|steps| steps.knows_a_body()), "the bodies go on in the image after the cut");
    }

    #[test]
    fn hair_is_told_once_and_only_after_it_has_grown() {
        let of = |at: u64| Points { at, many: 4, on: [0.0; 3], low: [0.0; 3], cell: [1.0; 3], worn: false };
        let left = |hair: &Hair| hair.yet_to_be_told([0, 64, 200].map(of).to_vec()).iter().map(|of| of.at).collect::<Vec<_>>();
        let mut hair = Hair::default();
        assert!(left(&hair).is_empty(), "it is known where they will be, but what the image before left still lies there");
        hair.grows();
        assert_eq!(left(&hair), [0, 64, 200]);
        hair.told.push(0..128);
        assert_eq!(left(&hair), [200], "what was told is not told again");
        hair.grows();
        assert_eq!(left(&hair), [0, 64, 200], "they are new ones");
    }

    #[test]
    fn what_was_filled_is_known_by_the_submission_that_reads_it() {
        let filled = |from| Filled { from, to: 0, len: 4 };
        let ahead = Ahead {
            filled: [10, 20, 30].map(filled).to_vec(),
            filled_in: vec![(7, 2), (8, 2), (9, 3)],
            ..Ahead::default()
        };
        let read = |filled: &[Filled]| filled.iter().map(|filled| filled.from).collect::<Vec<_>>();
        let all: Vec<_> = ahead.each_filled().map(|(of, filled)| (of, read(filled))).collect();
        assert_eq!(all, [(7, vec![10, 20]), (8, vec![]), (9, vec![30])]);
    }

    #[test]
    fn what_was_filled_by_the_processor_moves_too() {
        let mut to = [0u8; 8];
        let filled = [Filled { from: 100, to: to.as_mut_ptr() as usize, len: 8 }, Filled { from: 200, to: 0, len: 8 }];
        filled_with(&filled, &[patch(98, &[0; 4], &[1, 2, 3, 4]), patch(106, &[0; 4], &[5, 6, 7, 8])]).for_each(|put| put.put());
        assert_eq!(to, [3, 4, 0, 0, 0, 0, 5, 6]);
    }

    #[test]
    fn the_patches_within_a_block_are_the_same_from_where_the_last_ones_were() {
        let mut last = 1u64;
        let mut next = move |most: u64| {
            last = last.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (last >> 33) % most
        };
        let mut at = 0;
        let patches: Vec<Patch> = (0..300)
            .map(|_| {
                at += 4 * next(12);
                let len = 4 * (1 + next(20)) as usize;
                at += len as u64;
                patch(at - len as u64, &vec![0; len], &vec![1; len])
            })
            .collect();
        let (laid, mut met) = (Laid::of(&patches), 0);
        let mut asks = |from: u64, len: u64| {
            assert_eq!(laid.within(from, from + len), within(&patches, from, from + len), "{len} bytes from {from}");
            met += laid.within(from, from + len).len();
        };
        (0..at + 200).step_by(3).for_each(|from| asks(from, 48));
        (0..5_000).for_each(|_| asks(next(at + 200), 1 + next(400)));
        assert!(met > 5_000 && Laid::of(&[]).within(0, 9).is_empty());
    }
}
