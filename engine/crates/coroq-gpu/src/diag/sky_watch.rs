// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use smallvec::SmallVec;
use windows::core::Interface;

use crate::device::object::This;
use crate::host::HostList;
use crate::submission::descriptor::{self, View};
use crate::textures::resource;

mod card;
mod once;

pub(crate) use card::given;
pub use card::title_hour_is_at;
#[cfg(test)]
pub(crate) use card::the_sun_is_looked_at_there;

const SWITCH: &str = "COROQ_SKY_WATCH";
const EVERY: Duration = Duration::from_secs(10);
const MOST_SAID: u32 = 10;
const MOST_MET: usize = 8;
const APART: f32 = 0.05;
const BRIGHTER: f32 = 1.25;

const ENTRY: u64 = 32;
const LIGHTS_ENTRY: u64 = 4;
const AIR_ENTRY: u64 = 17;
const AIR_BYTES: u64 = 0xF0;
const AIR_WORDS: usize = AIR_BYTES as usize / 4;
const AIR: [usize; 28] =
    [12, 13, 14, 15, 16, 17, 18, 19, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 52, 53, 54, 8, 9, 10, 11, 20];
const LIGHTS_FROM: u64 = 1240;
const LIGHTS_WORDS: usize = 9;
const LIGHTS: [usize; 6] = [0, 1, 2, 6, 7, 8];
const SCENE_ENTRY: u64 = 18;
const SCENE_BYTES: u64 = 0xD60;
const EYE_FROM: u64 = 192;
const EYE_WORDS: usize = 4;
const EYE: [usize; 3] = [0, 1, 2];
const LEAP: f32 = 200.0;
const SUN_ENTRY: u64 = 11;
const SUN_BYTES: u32 = 0x1A0;
const SUN_WORDS: usize = SUN_BYTES as usize / 4;
const SUN: [usize; 18] = [0, 1, 2, 4, 5, 6, 92, 93, 94, 12, 13, 14, 16, 17, 18, 96, 97, 98];
const DIRECTIONS: usize = 9;
const TURNED: f32 = 0.05;

const TABLES: [&str; 4] = ["the light let through", "the light scattered again", "the sky's first part", "the sky's second part"];

struct Program {
    hash: &'static str,
    writes: &'static [(usize, u64)],
    reads: &'static [(usize, u64)],
}

const FIRST: &str = "53e3931a17a13ac5";
const SEEN_FROM_THE_EYE: &str = "26b8bbb2e7ae4dc6";
const LAST: &str = "348e1e8c414c7eca";
const PROGRAMS: [Program; 4] = [
    Program { hash: FIRST, writes: &[(0, 2)], reads: &[] },
    Program { hash: "545138fdb1d94e1b", writes: &[(1, 2)], reads: &[] },
    Program { hash: SEEN_FROM_THE_EYE, writes: &[(2, 2), (3, 3)], reads: &[(0, 1), (1, 0)] },
    Program { hash: LAST, writes: &[], reads: &[(2, 6), (3, 5)] },
];

struct Taken {
    entry: u64,
    bytes: u64,
    goes_to: AtomicU64,
    comes_from: AtomicU64,
}

const COPIED: usize = 2;
static TAKEN: [Taken; COPIED] = [Taken::new(AIR_ENTRY, AIR_BYTES), Taken::new(SCENE_ENTRY, SCENE_BYTES)];
static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

impl Taken {
    const fn new(entry: u64, bytes: u64) -> Self {
        Taken { entry, bytes, goes_to: AtomicU64::new(0), comes_from: AtomicU64::new(0) }
    }

    fn there(&self, shared: u64) -> Option<u64> {
        match descriptor::view(shared + self.entry * ENTRY)? {
            View::Constant(to, _) => Some(to),
            _ => None,
        }
    }

    fn followed(&self, shared: u64) -> u64 {
        let Some(to) = self.there(shared) else { return 0 };
        if self.goes_to.swap(to, Relaxed) != to {
            self.comes_from.store(0, Relaxed);
        }
        self.comes_from.load(Relaxed)
    }

    fn sides(&self, shared: u64) -> Option<[u64; 2]> {
        let to = self.there(shared).filter(|&to| to == self.goes_to.load(Relaxed))?;
        Some([to, self.comes_from.load(Relaxed)])
    }
}

#[cfg(test)]
thread_local! {
    static SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Side {
    record: u64,
    object: usize,
    alias: usize,
    texture: usize,
}

type Link = (Side, Option<usize>);
type Given<const N: usize> = (u64, Option<[f32; N]>);

struct Followed<const N: usize> {
    said: Option<[f32; N]>,
    last: [f32; N],
}

struct Watch {
    images: u64,
    images_told: u64,
    unread: u64,
    said: u64,
    left: [u32; 2],
    spent: Duration,
    told_at: Option<Instant>,
    written: [Side; TABLES.len()],
    given: [Side; TABLES.len()],
    read: [Link; TABLES.len()],
    met: [Vec<Link>; TABLES.len()],
    air: Followed<{ AIR.len() }>,
    lights: Followed<{ LIGHTS.len() }>,
    eye: Option<[f32; EYE.len()]>,
    sun: Followed<{ SUN.len() }>,
}

impl<const N: usize> Followed<N> {
    const fn new() -> Self {
        Followed { said: None, last: [0.0; N] }
    }

    fn look(&mut self, now: [f32; N], strays: impl Fn(&[f32; N], &[f32; N]) -> bool) -> Option<[[f32; N]; 2]> {
        let last = std::mem::replace(&mut self.last, now);
        let said = *self.said.get_or_insert(now);
        strays(&said, &now).then(|| {
            self.said = Some(now);
            [said, last]
        })
    }
}

fn apart(was: f32, now: f32) -> bool {
    if was.is_finite() && now.is_finite() {
        (now - was).abs() > APART * was.abs().max(now.abs())
    } else {
        was.to_bits() != now.to_bits()
    }
}

fn air_strays<const N: usize>(was: &[f32; N], now: &[f32; N]) -> bool {
    was.iter().zip(now).any(|(&was, &now)| apart(was, now))
}

fn lights_stray(was: &[f32; LIGHTS.len()], now: &[f32; LIGHTS.len()]) -> bool {
    was.chunks_exact(3).zip(now.chunks_exact(3)).any(|(was, now)| {
        let [most_was, most_now] = [was, now].map(|light| light.iter().copied().fold(0.0, f32::max));
        let share = |light: f32, most: f32| if most > 0.0 { light / most } else { light };
        let coloured = was.iter().zip(now).any(|(&was, &now)| {
            let (was, now) = (share(was, most_was), share(now, most_now));
            if was.is_finite() && now.is_finite() { (now - was).abs() > APART } else { was.to_bits() != now.to_bits() }
        });
        coloured || most_now > BRIGHTER * most_was || most_was > BRIGHTER * most_now
    })
}

fn sun_strays(was: &[f32; SUN.len()], now: &[f32; SUN.len()]) -> bool {
    let turned = |(&was, &now): (&f32, &f32)| {
        if was.is_finite() && now.is_finite() { (now - was).abs() > TURNED } else { was.to_bits() != now.to_bits() }
    };
    let ((was_at, was_tints), (now_at, now_tints)) = (was.split_at(DIRECTIONS), now.split_at(DIRECTIONS));
    was_at.iter().zip(now_at).any(turned) || was_tints.iter().zip(now_tints).any(|(&was, &now)| apart(was, now))
}

fn listed(values: &[f32]) -> String {
    values.iter().map(f32::to_string).collect::<Vec<_>>().join(" ")
}

fn told((side, writer): &Link) -> String {
    let writer = writer.map_or("written by none of the sky's programs", |table| TABLES[table]);
    format!("view {:#x}, object {:#x}, alias {:#x}, texture {:#x} ({writer})", side.record, side.object, side.alias, side.texture)
}

impl Watch {
    const fn new() -> Self {
        const NOWHERE: Side = Side { record: 0, object: 0, alias: 0, texture: 0 };
        Watch {
            images: 0,
            images_told: 0,
            unread: 0,
            said: 0,
            left: [MOST_SAID; 2],
            spent: Duration::ZERO,
            told_at: None,
            written: [NOWHERE; TABLES.len()],
            given: [NOWHERE; TABLES.len()],
            read: [(NOWHERE, None); TABLES.len()],
            met: [const { Vec::new() }; TABLES.len()],
            air: Followed::new(),
            lights: Followed::new(),
            eye: None,
            sun: Followed::new(),
        }
    }

    fn writer(&self, read: &Side) -> Option<usize> {
        self.written.iter().position(|written| {
            written.texture != 0 && (written.texture == read.texture || written.object == read.alias)
        })
    }

    fn may_say(&mut self, at_once: bool) -> bool {
        let left = &mut self.left[usize::from(at_once)];
        let may = *left > 0;
        *left -= u32::from(may);
        self.said += 1;
        may
    }

    fn image(&mut self, air: Given<{ AIR.len() }>, lights: Given<{ LIGHTS.len() }>) -> Vec<String> {
        self.images += 1;
        let (image, mut out) = (self.images, Vec::new());
        self.unread += u64::from(air.1.is_none()) + u64::from(lights.1.is_none());
        if let Some(now) = air.1
            && let Some([said, last]) = self.air.look(now, air_strays)
            && self.may_say(air_strays(&last, &now))
        {
            out.push(format!(
                "image {image}: the title's numbers of the air are others: {} when last said, {} an image ago, {} now, read at {:#x}",
                listed(&said), listed(&last), listed(&now), air.0
            ));
        }
        if let Some(now) = lights.1
            && let Some([said, last]) = self.lights.look(now, lights_stray)
            && self.may_say(lights_stray(&last, &now))
        {
            out.push(format!(
                "image {image}: the title's light of the sun and of the moon for the sky is another: {} when last said, {} an image ago, \
                 {} now, read at {:#x}",
                listed(&said), listed(&last), listed(&now), lights.0
            ));
        }
        for (table, side) in self.given.into_iter().enumerate() {
            let now = (side, self.writer(&side));
            let was = std::mem::replace(&mut self.read[table], now);
            if self.met[table].contains(&now) {
                continue;
            }
            if !self.met[table].is_empty() && self.may_say(true) {
                out.push(format!("image {image}: {} is read elsewhere: {} an image ago, {} now", TABLES[table], told(&was), told(&now)));
            }
            let met = &mut self.met[table];
            if met.len() == MOST_MET {
                met.remove(0);
            }
            met.push(now);
        }
        out
    }

    fn eye(&mut self, (at, now): Given<{ EYE.len() }>) -> Option<String> {
        self.unread += u64::from(now.is_none());
        let now = now?;
        let last = self.eye.replace(now)?;
        let stays = last.iter().zip(&now).all(|(was, now)| was.to_bits() == now.to_bits() || (now - was).abs() <= LEAP);
        (!stays && self.may_say(true)).then(|| {
            format!(
                "image {}: the place of the planet the title's sky is seen from is another: {} an image ago, {} now, read at {at:#x}",
                self.images,
                listed(&last),
                listed(&now)
            )
        })
    }

    fn sun(&mut self, (at, now): Given<{ SUN.len() }>) -> Option<String> {
        self.unread += u64::from(now.is_none());
        let now = now?;
        let [said, last] = self.sun.look(now, sun_strays)?;
        self.may_say(sun_strays(&last, &now)).then(|| {
            format!(
                "image {}: where the title's sky has its sun and what tints it are others: {} when last said, {} an image ago, {} now, read \
                 at {at:#x}",
                self.images,
                listed(&said),
                listed(&last),
                listed(&now)
            )
        })
    }

    fn line(&mut self) -> String {
        let images = self.images - std::mem::replace(&mut self.images_told, self.images);
        self.left = [MOST_SAID; 2];
        let each = std::mem::take(&mut self.spent).as_secs_f64() * 1e6 / images.max(1) as f64;
        let tables: Vec<String> = TABLES.iter().zip(&self.read).map(|(name, link)| format!("{name}: {}", told(link))).collect();
        format!(
            "{images} images of the sky since the last line, {each:.1} us of the processor each; the light of the sun and of the moon for it \
             {}; the sun of the sky and its tints {}; the air {}; seen from {}; {}; not read {} times and {} changes since the start",
            listed(&self.lights.last),
            listed(&self.sun.last),
            listed(&self.air.last),
            self.eye.as_ref().map_or_else(|| "a place not known".to_owned(), |eye| listed(eye)),
            tables.join("; "),
            self.unread,
            self.said
        )
    }
}

fn asked_by(value: Option<&str>) -> bool {
    value.is_some_and(|asked| matches!(asked.trim(), "1" | "on" | "true"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Watched {
    Nothing,
    OnceASecond,
    EveryImage,
}

fn watched_by(every_image: Option<&str>, card: Option<bool>) -> Watched {
    match (asked_by(every_image), card) {
        (true, _) => Watched::EveryImage,
        (false, Some(_)) => Watched::OnceASecond,
        (false, None) => Watched::Nothing,
    }
}

fn watched() -> Watched {
    static WATCHED: OnceLock<Watched> = OnceLock::new();
    *WATCHED.get_or_init(|| {
        let watched = watched_by(std::env::var(SWITCH).ok().as_deref(), card::asked());
        (if watched == Watched::EveryImage { card::Open::ALL } else { card::Open::default() }).kept();
        tracing::info!(
            "sky watch: the numbers the title's sky is made from are {} ({SWITCH}=1: in every image, with its tables)",
            match watched {
                Watched::Nothing => "not looked at",
                Watched::OnceASecond => "looked at in one image a second, each of the four in its turn",
                Watched::EveryImage => "looked at in every image, and its tables with them",
            }
        );
        watched
    })
}

pub(crate) fn watches(hash: &str) -> bool {
    PROGRAMS.iter().any(|program| program.hash == hash) && watched() != Watched::Nothing
}

pub(crate) fn copied(to: u64, from: u64, len: u64) {
    if let Some(taken) = TAKEN.iter().find(|taken| taken.bytes == len && taken.goes_to.load(Relaxed) == to) {
        taken.comes_from.store(from, Relaxed);
    }
}

fn side(entry: u64) -> Side {
    let record = descriptor::record_words(entry);
    let Some(view) = descriptor::view(entry) else { return Side { record, ..Side::default() } };
    let object = match descriptor::host::placed_texture(&view).unwrap_or(view) {
        View::Shader(object, _) | View::Unordered(object, ..) => object,
        _ => return Side { record, ..Side::default() },
    };
    let alias = resource::alias_of(object as This).map_or(0, |other| other as usize);
    let texture = resource::made_side(object as This).map_or(0, |(copy, _)| copy.texture.as_raw() as usize);
    Side { record, object, alias, texture }
}

fn numbers<const N: usize>(at: u64) -> Option<[f32; N]> {
    let mut bytes = [[0u8; 4]; N];
    let read = at != 0 && crate::host::read_title(at as *const u8, bytes.as_flattened_mut());
    read.then(|| bytes.map(f32::from_le_bytes))
}

fn air(shared: u64) -> Given<AIR_WORDS> {
    let from = TAKEN[0].followed(shared);
    (from, numbers(from))
}

fn eye(shared: u64) -> Given<EYE_WORDS> {
    let from = Some(TAKEN[1].followed(shared)).filter(|&from| from != 0).map_or(0, |from| from + EYE_FROM);
    (from, numbers(from))
}

fn lights_at(shared: u64) -> Option<u64> {
    let record = descriptor::record_words(shared + LIGHTS_ENTRY * ENTRY);
    Some(descriptor::placed_address(record as u32, (record >> 32) as u32)? + LIGHTS_FROM)
}

fn lights(shared: u64) -> Given<LIGHTS_WORDS> {
    lights_at(shared).map_or((0, None), |from| (from, numbers(from)))
}

fn sun_at(own: u64) -> Option<u64> {
    match descriptor::view(own + SUN_ENTRY * ENTRY)? {
        View::Constant(at, SUN_BYTES) => Some(at),
        _ => None,
    }
}

fn sun(own: u64) -> Given<SUN_WORDS> {
    sun_at(own).map_or((0, None), |at| (at, numbers(at)))
}

fn some<const N: usize, const M: usize>((from, all): Given<N>, words: [usize; M]) -> Given<M> {
    (from, all.map(|all| words.map(|word| all[word])))
}

#[derive(Clone, Copy, Default)]
struct Read {
    air: Given<AIR_WORDS>,
    lights: Given<LIGHTS_WORDS>,
    eye: Given<EYE_WORDS>,
    sun: Given<SUN_WORDS>,
}

impl Read {
    fn of(shared: u64, own: u64, open: card::Open) -> Read {
        Read {
            air: if open.has(card::Of::Air) { air(shared) } else { (0, None) },
            lights: if open.has(card::Of::Lights) { lights(shared) } else { (0, None) },
            eye: if open.has(card::Of::Eye) { eye(shared) } else { (0, None) },
            sun: if open.has(card::Of::Sun) { sun(own) } else { (0, None) },
        }
    }

    fn marks(&self) -> [Option<u64>; card::KINDS] {
        [
            self.air.1.as_ref().map(card::mark_of),
            self.lights.1.as_ref().map(card::mark_of),
            self.eye.1.as_ref().map(card::mark_of),
            some(self.sun, SUN).1.as_ref().map(card::mark_of),
        ]
    }
}

fn looks(list: &HostList, hash: &str, shared: u64, own: u64, open: card::Open) {
    let looked_at: &[(card::Of, u64)] = match hash {
        FIRST => &[(card::Of::Air, shared)],
        SEEN_FROM_THE_EYE => &[(card::Of::Eye, shared)],
        LAST => &[(card::Of::Lights, shared), (card::Of::Sun, own)],
        _ => &[],
    };
    looked_at.iter().filter(|(of, _)| open.has(*of)).for_each(|&(of, table)| card::looks(list, of, table));
}

fn say(lines: Vec<String>) {
    for line in lines {
        tracing::info!("sky watch: {line}");
        #[cfg(test)]
        SAID.with_borrow_mut(|said| said.push(line));
    }
}

pub(crate) fn dispatched(list: &HostList, hash: &str, shared: u64, own: u64) {
    if watched() == Watched::OnceASecond {
        return once::dispatched(list, hash, shared, own);
    }
    let begun = Instant::now();
    let Some(program) = PROGRAMS.iter().find(|program| program.hash == hash) else { return };
    let sides = move |tables: &'static [(usize, u64)]| tables.iter().map(move |&(table, entry)| (table, side(own + entry * ENTRY)));
    let written: SmallVec<[(usize, Side); 2]> = sides(program.writes).collect();
    let read: SmallVec<[(usize, Side); 2]> = sides(program.reads).collect();
    let given = (program.hash == LAST).then(|| Read::of(shared, own, card::Open::ALL));
    looks(list, program.hash, shared, own, card::Open::ALL);
    let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    for (table, side) in written {
        watch.written[table] = side;
    }
    for (table, side) in read {
        watch.given[table] = side;
    }
    let Some(read) = given else {
        watch.spent += begun.elapsed();
        return;
    };
    let mut lines = watch.image(some(read.air, AIR), some(read.lights, LIGHTS));
    lines.extend(watch.eye(some(read.eye, EYE)));
    lines.extend(watch.sun(some(read.sun, SUN)));
    lines.extend(card::image(watch.images, read.marks()));
    watch.spent += begun.elapsed();
    if watch.told_at.is_none_or(|at| at.elapsed() >= EVERY) {
        watch.told_at = Some(Instant::now());
        lines.push(watch.line() + &card::line(MOST_SAID));
    }
    drop(watch);
    say(lines);
}

#[cfg(test)]
pub(crate) mod tests {
    use std::array::from_fn;

    use super::*;

    const NOON: [f32; 6] = [99_358.0, 99_358.0, 99_358.0, 0.2, 0.2, 0.2];

    pub(crate) const WRITTEN: usize = 0x1800;

    pub(crate) fn the_sky_is_read_where_the_title_writes_it(title: usize, written: usize) {
        #[repr(align(32))]
        struct Table([[u32; 8]; AIR_ENTRY as usize + 1]);
        const CARD: u64 = 0xd_b84b_9280;
        const BLOCK: usize = 0x1000;
        let put = |at: usize, values: &[f32]| unsafe {
            std::ptr::copy_nonoverlapping(values.as_ptr(), (written + at) as *mut f32, values.len());
        };
        let numbers: [f32; AIR_WORDS] = from_fn(|n| if n == 8 { 6_330.7 } else { 3.0 + n as f32 });
        put(0, &numbers);
        put(BLOCK + LIGHTS_FROM as usize, &[7.0, 8.0, 9.0, 0.0, 0.0, 0.0, 0.1, 0.2, 0.3]);

        let mut table = Table([[0; 8]; AIR_ENTRY as usize + 1]);
        let shared = table.0.as_mut_ptr() as u64;
        descriptor::create_cbv(std::ptr::null(), &[CARD as u32, (CARD >> 32) as u32, 0x100, 0], shared + AIR_ENTRY * ENTRY);
        let block = (written + BLOCK) as u64;
        let (mut resource, mut desc) = ([0u32; 14], [0u32; 16]);
        [resource[0], resource[4], resource[6], resource[7], resource[9], resource[11]] = [1, 0x800, 1, 1 | 1 << 16, 1, 1];
        [desc[1], desc[10], desc[11]] = [1, block as u32, (block >> 32) as u32];
        descriptor::create_placed_srv(std::ptr::null(), &resource, &desc, shared + LIGHTS_ENTRY * ENTRY);

        let there = (title + BLOCK) as u64 + LIGHTS_FROM;
        assert_eq!(some(lights(shared), LIGHTS), (there, Some([7.0, 8.0, 9.0, 0.1, 0.2, 0.3])), "the light, by the view the title made");
        assert_eq!(air(shared), (0, None), "its copy has not been seen");
        for from in [title, written] {
            copied(CARD, from as u64, AIR_BYTES);
            assert_eq!(air(shared), (from as u64, Some(numbers)), "the air, copied from {from:#x}");
        }
    }

    fn clear() -> [f32; AIR.len()] {
        from_fn(|n| [8.0, 0.0058, 0.013_56, 0.0331, 1.2, 0.003_996][n % 6])
    }

    fn a_side(n: usize) -> Side {
        Side { record: n as u64, object: 0x100 * n, alias: 0, texture: 0x1000 * n }
    }

    fn at_noon() -> Watch {
        let mut watch = Watch::new();
        watch.written = from_fn(|n| a_side(n + 1));
        watch.given = watch.written;
        assert!(watch.image((1, Some(clear())), (2, Some(NOON))).is_empty(), "the first image is no change");
        watch
    }

    #[test]
    fn a_red_sun_is_said_once_with_what_it_was() {
        let mut watch = at_noon();
        let red = [99_358.0, 9_935.8, 5_961.48, 0.2, 0.2, 0.2];
        let lines = watch.image((1, Some(clear())), (0x4d8, Some(red)));
        assert_eq!(lines.len(), 1, "{lines:?}");
        for told in ["image 2", "99358 99358 99358", "99358 9935.8 5961.48", "0x4d8"] {
            assert!(lines[0].contains(told), "{told} is not in {}", lines[0]);
        }
        assert!(watch.image((1, Some(clear())), (2, Some(red))).is_empty());
        assert!(watch.line().contains("99358 9935.8 5961.48"), "the usual line says what it is now");
    }

    #[test]
    fn a_day_that_goes_by_is_said_by_steps_and_not_at_each_image() {
        let mut watch = at_noon();
        let said: usize = (1..=90)
            .map(|n| {
                let less = 1.0 - 0.001 * n as f32;
                let sun = [99_358.0, 99_358.0 * less, 99_358.0 * less, 0.2, 0.2, 0.2];
                watch.image((1, Some(clear().map(|x| x * less))), (2, Some(sun))).len()
            })
            .sum();
        assert_eq!(said, 2, "nine in a hundred: one step of the sun, one of the air");
    }

    #[test]
    fn a_number_that_is_none_is_said_and_one_not_read_is_counted() {
        let mut watch = at_noon();
        let mut air = clear();
        air[5] = f32::NAN;
        assert_eq!(watch.image((1, Some(air)), (2, None)).len(), 1);
        assert!(watch.image((1, Some(air)), (0, None)).is_empty());
        assert!(watch.line().contains("not read 2 times and 1 changes since"), "{}", watch.line());
    }

    #[test]
    fn a_table_read_elsewhere_than_where_it_was_written_is_said() {
        let mut watch = at_noon();
        let good = watch.written;
        let mut lost = good;
        lost[2] = Side { texture: 0x9000, ..good[2] };
        watch.given = lost;
        let lines = watch.image((1, Some(clear())), (2, Some(NOON)));
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("the sky's first part is read elsewhere"));
        assert!(lines[0].contains("texture 0x3000 (the sky's first part) an image ago"));
        assert!(lines[0].contains("texture 0x9000 (written by none of the sky's programs) now"));
        lost[2] = good[3];
        watch.given = lost;
        let lines = watch.image((1, Some(clear())), (2, Some(NOON)));
        assert!(lines[0].contains("texture 0x4000 (the sky's second part) now"), "{lines:?}");
        for given in [good, lost, good] {
            watch.given = given;
            assert!(watch.image((1, Some(clear())), (2, Some(NOON))).is_empty(), "both were met before");
        }
    }

    #[test]
    fn a_table_read_through_the_one_written_has_its_writer() {
        let mut watch = at_noon();
        let through = Side { record: 9, object: 0x900, alias: 0x200, texture: 0x9000 };
        assert_eq!(watch.writer(&through), Some(1));
        watch.written[1] = Side::default();
        assert_eq!(watch.writer(&through), None);
        assert_eq!(watch.writer(&Side::default()), None);
    }

    #[test]
    fn the_log_is_not_filled_and_a_sudden_change_has_room_of_its_own() {
        let mut watch = at_noon();
        let dawn = |n: i32| clear().map(|x| x * 0.9f32.powi(n));
        let slow = |watch: &mut Watch| (1..=100).map(|n| watch.image((1, Some(dawn(n))), (2, Some(NOON))).len()).sum::<usize>();
        let red = [1.0, 0.0, 0.0, 0.2, 0.2, 0.2];
        assert_eq!(slow(&mut watch), MOST_SAID as usize);
        assert!(watch.line().contains(" 100 changes since the start"));
        let blinks = (0..1_000).map(|n| watch.image((1, Some(dawn(100))), (2, Some(if n % 2 == 0 { red } else { NOON }))).len());
        assert_eq!(blinks.sum::<usize>(), MOST_SAID as usize);
        watch.line();
        assert_eq!(watch.image((1, Some(dawn(100))), (2, Some(red))).len(), 1, "each line of the whole gives room again");
    }

    #[test]
    fn a_slow_dawn_leaves_room_for_a_red_sky() {
        let mut watch = at_noon();
        let mut air = clear();
        let steps = (0..400).map(|_| {
            air = air.map(|x| x * 0.99);
            watch.image((1, Some(air)), (2, Some(NOON))).len()
        });
        assert_eq!(steps.sum::<usize>(), MOST_SAID as usize);
        assert_eq!(watch.image((1, Some(air)), (2, Some([1.0, 0.0, 0.0, 0.2, 0.2, 0.2]))).len(), 1);
    }

    #[test]
    fn a_leap_of_the_planet_the_sky_is_seen_from_is_said_and_a_ride_is_not() {
        let mut watch = at_noon();
        let ride = (0..500).map(|n| [765.0 + 50.0 * n as f32, 810.0, -17.0]).filter_map(|eye| watch.eye((0x18, Some(eye))));
        assert_eq!(ride.count(), 0);
        for leap in [[5.0e6, 810.0, -17.0], [f32::NAN, 810.0, -17.0]] {
            let line = watch.eye((0x18, Some(leap))).expect("said");
            assert!(line.contains(&format!("{} 810 -17 now, read at 0x18", leap[0])), "{line}");
            assert_eq!(watch.eye((0x18, Some(leap))), None, "once");
        }
        assert_eq!(watch.eye((0, None)), None);
        assert!(watch.line().contains("; seen from NaN 810 -17; "), "{}", watch.line());
    }

    #[test]
    fn a_sun_that_drops_for_the_sky_alone_is_said_and_its_day_is_not() {
        let mut watch = at_noon();
        let sky = |height: f32, tint: f32| -> [f32; SUN.len()] {
            let flat = (1.0 - height * height).sqrt();
            from_fn(|n| if n < DIRECTIONS { [0.0, -flat, height][n % 3] } else { [0.7, 0.6, 1.0][n % 3] * tint })
        };
        let day = (0..60).filter_map(|n| watch.sun((0x11, Some(sky(0.65 - 0.0005 * n as f32, 1.0)))));
        assert_eq!(day.count(), 0);
        let line = watch.sun((0x11, Some(sky(0.03, 1.0)))).expect("said");
        assert!(line.contains(" 0.03 ") && line.ends_with("read at 0x11"), "{line}");
        assert_eq!(watch.sun((0x11, Some(sky(0.03, 1.0)))), None, "once");
        assert!(watch.sun((0x11, Some(sky(0.03, 0.5)))).is_some(), "a tint");
        assert_eq!(watch.sun((0, None)), None);
        assert!(watch.line().contains("; the sun of the sky and its tints 0 -0.99954"), "{}", watch.line());
    }

    #[test]
    fn it_looks_once_a_second_until_every_image_is_asked_for() {
        for every_image in [None, Some(""), Some("0"), Some("off")] {
            assert_eq!([None, Some(false), Some(true)].map(|card| watched_by(every_image, card)), [
                Watched::Nothing,
                Watched::OnceASecond,
                Watched::OnceASecond
            ]);
        }
        for card in [None, Some(false), Some(true)] {
            assert_eq!([Some("1"), Some(" on ")].map(|asked| watched_by(asked, card)), [Watched::EveryImage; 2]);
        }
    }

    #[test]
    fn each_table_read_is_one_that_is_written() {
        let of = |tables: fn(&Program) -> &'static [(usize, u64)]| {
            let mut all: Vec<usize> = PROGRAMS.iter().flat_map(tables).map(|&(table, _)| table).collect();
            all.sort_unstable();
            all
        };
        assert_eq!(of(|program| program.writes), [0, 1, 2, 3]);
        assert_eq!(of(|program| program.reads), [0, 1, 2, 3]);
    }

    #[test]
    fn the_numbers_are_read_where_the_titles_table_says() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        const AT: u64 = 0x7a_0000_0000;
        const TAG: u32 = 0x4549_5676;
        const CARD: u64 = 0xd_b84b_9280;
        let title = unsafe { VirtualAlloc(AT as *const _, 0x1_0000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as u64;
        assert_eq!(title, AT);
        let [table, written, block] = [0x0, 0x1000, 0x2000].map(|at| title + at);
        let put = |at: u64, words: &[u32]| unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), at as *mut u32, words.len()) };
        assert_eq!((air(table), lights(table)), ((0, None), (0, None)), "nothing is told of yet");

        put(table + 17 * 32, &[TAG, CARD as u32, 1 << 30 | 0xF0 << 15 | (CARD >> 32) as u32]);
        put(table + 4 * 32, &[TAG, block as u32, 2 << 30 | (block >> 32) as u32]);
        let numbers: [u32; AIR_WORDS] = from_fn(|n| (n as f32).to_bits());
        put(written, &numbers);
        put(block + 1240, &[7.0f32, 8.0, 9.0].map(f32::to_bits));
        put(block + 1264, &[0.1f32, 0.2, 0.3].map(f32::to_bits));
        assert_eq!(some(lights(table), LIGHTS), (block + 1240, Some([7.0, 8.0, 9.0, 0.1, 0.2, 0.3])));
        assert_eq!(air(table), (0, None), "its copy has not been seen");
        copied(CARD, written, 0xD0);
        copied(CARD + 0x100, written, AIR_BYTES);
        assert_eq!(air(table), (0, None), "neither of these is its copy");
        copied(CARD, written, AIR_BYTES);
        assert_eq!(some(air(table), AIR), (written, Some(AIR.map(|word| word as f32))));

        let scene = CARD + 0x3E00;
        put(table + 18 * 32, &[TAG, scene as u32, 1 << 30 | 0xD60 << 15 | (scene >> 32) as u32]);
        put(written + 192, &[765.0f32, 810.0, -17.0, 0.0].map(f32::to_bits));
        assert_eq!(eye(table), (0, None), "its copy has not been seen");
        copied(scene, written, AIR_BYTES);
        assert_eq!(eye(table), (0, None), "the copy of another length is not its own");
        copied(scene, written, SCENE_BYTES);
        assert_eq!(some(eye(table), EYE), (written + 192, Some([765.0, 810.0, -17.0])));
        assert_eq!(air(table).0, written, "each has its own");

        assert_eq!(sun(table), (0, None), "no such view");
        put(table + 11 * 32, &[TAG, block as u32, 1 << 30 | 0xF0 << 15 | (block >> 32) as u32]);
        assert_eq!(sun(table), (0, None), "a view of another length");
        put(table + 11 * 32, &[TAG, block as u32, 1 << 30 | 0x1A0 << 15 | (block >> 32) as u32]);
        put(block + 23 * 16, &[0.1f32, 0.2, 0.3].map(f32::to_bits));
        assert_eq!(some(sun(table), [92, 93, 94]), (block, Some([0.1, 0.2, 0.3])));
        assert_eq!(side(table + 4 * 32).texture, 0, "a buffer is no table of the sky");
    }
}
