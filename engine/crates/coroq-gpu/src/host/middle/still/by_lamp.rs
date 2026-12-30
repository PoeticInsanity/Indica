// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod judged;

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use smallvec::SmallVec;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::D3D12_WRITEBUFFERIMMEDIATE_PARAMETER;

use super::shorter::SHADOWS;
use super::{FILLED_ONCE, HELD, HELD_IN_ALL, Once, Word, kept, shares_its_memory};
use crate::device::object::This;
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::pipeline::host::Stage;
use crate::presentation::middle_image;
use crate::submission::keep_contents;
use crate::textures::resource::{HostTexture, made_side};
pub(in crate::host::middle) use judged::{Lamps, taken};

const SWITCHES: [&str; 2] = ["COROQ_MIDDLE_IMAGE_STILL_LAMPS", "COROQ_MIDDLE_IMAGE_STILL_SUN"];
const LAMPS: usize = 40;
const SUNS: usize = 2;
const SLICES: usize = kept::SLICES_OF_THE_SUN as usize;
const MAPS: usize = LAMPS + SUNS * SLICES;
const WHOLE: usize = MAPS;
const AGAIN: usize = WHOLE + SUNS;
const TENTHS_NOBODY_SEES: u32 = 15;
const THE_SORTS: u8 = 63;
const ALLOWS_DEPTH: u32 = 2;
const RESTS_FOR: u64 = 8;
const LOOKED_BACK: usize = 8;
const SORTS: [u64; 2] = [0x764ca63daec9c616, 0x87bf9e3f2bf2f052];
const COPIES: [u64; 2] = [0xec982aaadc623a49, 0x2155d2afcd8c406d];

const _: () = assert!(HELD_IN_ALL as usize + AGAIN <= 63 && MAPS <= THE_SORTS as usize);

static TURNS: [Turns; 2] = [Turns::of(SWITCHES[0]), Turns::of(SWITCHES[1])];
static IMAGES: AtomicU64 = AtomicU64::new(0);
static KNOWN: Mutex<[Option<Map<HostTexture>>; LAMPS]> = Mutex::new([const { None }; LAMPS]);
static KNOWN_SUNS: Mutex<[Option<Map<HostTexture>>; SUNS]> = Mutex::new([const { None }; SUNS]);

pub(crate) type Place = (u64, u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    Bytes(Place),
    Map(usize),
    NotAllSaid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Lamp,
    Sun,
}

impl Kind {
    const ALL: [Kind; 2] = [Kind::Lamp, Kind::Sun];

    const fn maps(self) -> u64 {
        const OF_THE_LAMPS: u64 = (1 << LAMPS) - 1;
        match self {
            Kind::Lamp => OF_THE_LAMPS,
            Kind::Sun => (1 << MAPS) - 1 & !OF_THE_LAMPS,
        }
    }

    fn of(lamp: u8) -> Kind {
        if usize::from(lamp) < LAMPS { Kind::Lamp } else { Kind::Sun }
    }
}

pub(crate) type Tells<'a> = &'a mut dyn FnMut(Reading);

struct Map<T> {
    at: usize,
    texture: Weak<T>,
    seen: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Why {
    Moves,
    Program,
    Written,
    Unread,
    Filled,
    Twice,
    Memory,
    Early,
    Sorted,
    Anew,
    Untold,
    Across,
}

impl Why {
    const ALL: [Why; 12] = [
        Why::Moves,
        Why::Program,
        Why::Written,
        Why::Unread,
        Why::Filled,
        Why::Twice,
        Why::Memory,
        Why::Early,
        Why::Sorted,
        Why::Anew,
        Why::Untold,
        Why::Across,
    ];

    fn said(self) -> &'static str {
        match self {
            Why::Moves => "something goes on in their light",
            Why::Program => "a program that writes elsewhere as well draws in them",
            Why::Written => "they read what the card writes",
            Why::Unread => "a program that says not all it reads draws in them",
            Why::Filled => "something else than a draw fills them",
            Why::Twice => "they are drawn more than once an image",
            Why::Memory => "their memory is not kept",
            Why::Early => "they were recorded before the image in the middle came",
            Why::Sorted => "what is drawn in them is sorted anew",
            Why::Anew => "the map they begin with was drawn in the same image",
            Why::Untold => "something they read goes on, how far is not known",
            Why::Across => "a program draws across the slices of the sun",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Begun(u64),
    Drawn,
    Read,
    Reads(Reading),
    Refused(Why),
}

impl What {
    fn has_an_order(self) -> bool {
        matches!(self, What::Begun(_) | What::Drawn | What::Read)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Note {
    lamp: u8,
    what: What,
}

#[derive(Default)]
pub(in crate::host) struct Notes {
    each: Vec<Note>,
    onto: Vec<usize>,
}

impl Notes {
    fn fills(&mut self, map: usize) {
        if !self.onto.iter().rev().take(LOOKED_BACK).any(|&lately| lately == map) {
            self.onto.push(map);
        }
    }

    fn add(&mut self, lamp: u8, what: What) {
        let note = Note { lamp, what };
        let mut lately = self.each.iter().rev().take(LOOKED_BACK);
        let is_said = match what {
            What::Begun(_) => false,
            What::Drawn | What::Read => lately.find(|note| note.lamp == lamp && note.what.has_an_order()) == Some(&note),
            What::Reads(_) | What::Refused(_) => lately.any(|lately| *lately == note),
        };
        if !is_said {
            self.each.push(note);
        }
    }

    pub(in crate::host) fn forget(&mut self) {
        self.each.clear();
        self.onto.clear();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Not,
    Counts,
    Keeps,
    WhereNobodySees { tenths: u32 },
}

impl Asked {
    fn by_sight(self) -> Option<f32> {
        match self {
            Asked::WhereNobodySees { tenths } => Some(tenths as f32 / 10.0),
            _ => None,
        }
    }

    fn leaves_out(self) -> bool {
        matches!(self, Asked::Keeps | Asked::WhereNobodySees { .. })
    }

    fn says_why(self) -> bool {
        matches!(self, Asked::Counts | Asked::WhereNobodySees { .. })
    }
}

fn asked_by(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("1" | "on" | "true") => Asked::Keeps,
        Some("count") => Asked::Counts,
        Some("seen") => Asked::WhereNobodySees { tenths: TENTHS_NOBODY_SEES },
        Some(value) => {
            let points = value.strip_prefix("seen:").and_then(|points| points.trim().parse::<f32>().ok());
            let points = points.filter(|points| (0.1..=1e6).contains(points));
            points.map_or(Asked::Not, |points| Asked::WhereNobodySees { tenths: (points * 10.0) as u32 })
        }
        None => Asked::Not,
    }
}

pub(crate) fn asked() -> bool {
    super::super::moves() && Kind::ALL.into_iter().any(|kind| what_is_asked(kind) != Asked::Not)
}

fn holding() -> u64 {
    let held = |kind: &Kind| what_is_asked(*kind).leaves_out();
    Kind::ALL.into_iter().filter(held).fold(0, |maps, kind| maps | kind.maps())
}

fn what_is_asked(kind: Kind) -> Asked {
    static ASKED: [OnceLock<Asked>; 2] = [const { OnceLock::new() }; 2];
    *ASKED[kind as usize].get_or_init(|| {
        let switch = SWITCHES[kind as usize];
        let asked = asked_by(middle_image::given(switch).as_deref());
        let why_not = match () {
            () if kind == Kind::Lamp && kept::keeps().lamps || kind == Kind::Sun && kept::keeps().sun => {
                Some("they are asked for in COROQ_MIDDLE_IMAGE_KEEPS already")
            }
            () if !keep_contents::on() => Some("the contents of the textures are not kept (COROQ_KEEP_CONTENTS=0)"),
            () => None,
        };
        if asked != Asked::Not {
            tracing::info!(
                target: "coroq_gpu::host",
                ?asked,
                without = why_not.unwrap_or_default(),
                "the image in the middle {} {} from the title's image where all that is drawn in them reads the same as in it, or \
                 with seen where nothing drawn in them goes further than one point and a half on a screen of 1440 lines, and draws \
                 the others again ({switch}: off by default, 1 on, seen or seen:<points>, count to count them and draw them all)",
                if why_not.is_none() { "takes" } else { "does not take" },
                if kind == Kind::Lamp { "the shadows of a lamp" } else { "a slice of the sun's shadows" }
            );
        }
        if why_not.is_none() { asked } else { Asked::Not }
    })
}

fn kind_of(texture: &HostTexture) -> Option<Kind> {
    let kind = match texture.size() {
        _ if texture.flags() & ALLOWS_DEPTH == 0 => return None,
        size if kept::is_a_lamps(size) => Kind::Lamp,
        size if kept::is_the_suns(size) => Kind::Sun,
        _ => return None,
    };
    (what_is_asked(kind) != Asked::Not).then_some(kind)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Maps {
    first: u8,
    many: u8,
}

impl Maps {
    fn each(self) -> std::ops::Range<u8> {
        self.first..self.first + self.many
    }

    fn only(self, slice: u8) -> Maps {
        Maps { first: self.first + slice, many: 1 }
    }
}

fn place_of<T>(known: &mut [Option<Map<T>>], texture: &Arc<T>, now: u64) -> Option<u8> {
    let at = Arc::as_ptr(texture) as usize;
    let is_it = |map: &Map<T>| map.at == at && map.texture.strong_count() != 0;
    let is_free = |map: &Option<Map<T>>| map.as_ref().is_none_or(|map| now - map.seen >= RESTS_FOR);
    let there = known.iter().position(|map| map.as_ref().is_some_and(is_it));
    let lamp = there.or_else(|| known.iter().position(is_free))?;
    known[lamp] = Some(Map { at, texture: Arc::downgrade(texture), seen: now });
    Some(lamp as u8)
}

pub(crate) fn is_followed(texture: &HostTexture) -> bool {
    kind_of(texture) == Some(Kind::Lamp) && !shares_its_memory(texture)
}

fn maps_of(kind: Kind, texture: &Arc<HostTexture>) -> Option<Maps> {
    let now = IMAGES.load(Relaxed);
    match kind {
        Kind::Lamp => Some(Maps { first: place_of(&mut *super::super::lock(&KNOWN), texture, now)?, many: 1 }),
        Kind::Sun => {
            let sun = place_of(&mut *super::super::lock(&KNOWN_SUNS), texture, now)?;
            Some(Maps { first: LAMPS as u8 + sun * SLICES as u8, many: SLICES as u8 })
        }
    }
}

fn filled_maps(list: &HostList, texture: &Arc<HostTexture>) -> Option<(Kind, Maps)> {
    let kind = kind_of(texture)?;
    list.notes_the_lamps(|notes| notes.fills(Arc::as_ptr(texture) as usize));
    Some((kind, maps_of(kind, texture)?))
}

fn slice_of([x, y, width, height]: [f32; 4], [side, _]: [u32; 2]) -> Option<u8> {
    let side = side as f32;
    let slice = y / side;
    let is_one = [x, width, height] == [0.0, side, side] && slice.fract() == 0.0 && (0.0..SLICES as f32).contains(&slice);
    is_one.then_some(slice as u8)
}

struct Lit {
    kind: Kind,
    maps: Maps,
    size: [u32; 2],
    refused: Option<Why>,
}

fn lit(list: &HostList, map: This) -> Option<Lit> {
    let (texture, twin) = made_side(map)?;
    let (kind, maps) = filled_maps(list, &texture)?;
    let kept = keep_contents::everyone() || texture.keeper();
    let refused = match () {
        () if twin.is_some_and(|twin| twin.through.is_some()) || !kept || shares_its_memory(&texture) => Some(Why::Memory),
        () if super::super::lock(&FILLED_ONCE).contains_key(&(Arc::as_ptr(&texture) as usize)) => Some(Why::Filled),
        () if !super::super::comes() => Some(Why::Early),
        () => None,
    };
    Some(Lit { kind, maps, size: texture.size(), refused })
}

fn draws_only(stages: &[Stage]) -> bool {
    let stores = |stage: &Stage| {
        let made = stage.translated();
        made.stores || made.stores_by_address || made.stores_images || !stage.root_uavs.is_empty()
    };
    !stages.iter().any(stores)
}

const SAID_AT_MOST: usize = 256;

pub(crate) fn say_what_is_written(texture: &HostTexture) {
    static SAID: Mutex<BTreeSet<[u32; 4]>> = Mutex::new(BTreeSet::new());
    let ([width, height], [_, _, slices]) = (texture.size(), texture.shape());
    let mut said = super::super::lock(&SAID);
    let counts = what_is_asked(Kind::Lamp) == Asked::Counts;
    if counts && said.len() < SAID_AT_MOST && said.insert([width, height, slices, texture.flags()]) {
        tracing::info!(
            target: "coroq_gpu::host",
            width,
            height,
            slices,
            flags = texture.flags(),
            "the image in the middle: what goes in a lamp's shadows reads a texture the card writes ({}, said once for each shape)",
            SWITCHES[0]
        );
    }
}

fn say(kind: Kind, stage: Option<&Stage>, why: Why) {
    static SAID: Mutex<BTreeSet<(u64, Why)>> = Mutex::new(BTreeSet::new());
    let Some(stage) = stage.filter(|_| what_is_asked(kind).says_why()) else { return };
    let mut said = super::super::lock(&SAID);
    if said.len() < SAID_AT_MOST && said.insert((super::hashed(&stage.shader.hash).unwrap_or(0), why)) {
        tracing::info!(
            target: "coroq_gpu::host",
            program = stage.shader.hash,
            stage = stage.shader.stage,
            "the image in the middle: {} is drawn again as {} ({}, said once for each program)",
            if kind == Kind::Lamp { "a lamp" } else { "a slice of the sun" },
            why.said(),
            SWITCHES[kind as usize]
        );
    }
}

fn leaves_out(list: &HostList, place: usize, kind: u64) -> Option<Once<'_>> {
    list.list.leaves_out(Word::after_the_others(place)?, kind);
    HELD.fetch_add(1, Relaxed);
    Some(Once(list))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    AtEveryByte,
    AtWhatGoesOn,
}

pub(crate) fn drawn<'a>(
    list: &'a HostList,
    (map, viewport): (This, Option<[f32; 4]>),
    stages: &[Stage],
    reads: impl FnOnce(Look, Tells<'_>) -> Result<(), Why>,
) -> Option<Once<'a>> {
    made_with(list, (map, viewport), stages.first(), draws_only(stages), reads)
}

fn made_with<'a>(
    list: &'a HostList,
    (map, viewport): (This, Option<[f32; 4]>),
    first: Option<&Stage>,
    draws_only: bool,
    reads: impl FnOnce(Look, Tells<'_>) -> Result<(), Why>,
) -> Option<Once<'a>> {
    let Lit { kind, maps, size, refused } = lit(list, map)?;
    let slice = viewport.filter(|_| kind == Kind::Sun).and_then(|viewport| slice_of(viewport, size));
    let refused = refused.or((kind == Kind::Sun && slice.is_none()).then_some(Why::Across));
    let maps = slice.map_or(maps, |slice| maps.only(slice));
    let look = if what_is_asked(kind).by_sight().is_some() { Look::AtWhatGoesOn } else { Look::AtEveryByte };
    let mut all = SmallVec::<[Reading; 12]>::new();
    let draws_only = refused.map_or(Ok(()), Err).and_then(|()| if draws_only { Ok(()) } else { Err(Why::Program) });
    let known = draws_only.and_then(|()| reads(look, &mut |read| all.push(read)));
    if let Err(why) = known {
        say(kind, first, why);
    }
    list.notes_the_lamps(|notes| {
        for lamp in maps.each() {
            if let Err(why) = known {
                notes.add(lamp, What::Refused(why));
            }
            all.iter().for_each(|&read| notes.add(lamp, What::Reads(read)));
            notes.add(lamp, What::Drawn);
        }
    });
    known.ok()?;
    leaves_out(list, maps.first.into(), super::hashed(&first?.shader.hash)?)
}

fn copies_a_map(stage: &Stage) -> bool {
    let made = stage.translated();
    let is_one = super::hashed(&stage.shader.hash).is_some_and(is_a_copy);
    is_one && made.stores_images && !made.stores && !made.stores_by_address && stage.root_uavs.is_empty()
}

fn is_a_copy(program: u64) -> bool {
    #[cfg(test)]
    if super::super::lock(&for_test::COPIES).contains(&program) {
        return true;
    }
    COPIES.contains(&program)
}

pub(crate) type SlicesAgain = SmallVec<[(Word, RECT); SLICES]>;

fn slices_in(rects: Option<&[RECT]>, size @ [side, height]: [u32; 2]) -> Option<SmallVec<[u8; SLICES]>> {
    let all = [RECT { left: 0, top: 0, right: side as i32, bottom: height as i32 }];
    let rects = rects.unwrap_or(&all);
    if rects == all {
        return Some((0..SLICES as u8).collect());
    }
    let of = |rect: &RECT| slice_of([rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top].map(|n| n as f32), size);
    rects.iter().map(of).collect()
}

pub(super) fn cleared<'a>(
    list: &'a HostList, map: This, view: u64, rects: Option<&[RECT]>,
) -> Option<(Option<Once<'a>>, SlicesAgain)> {
    let Lit { kind, maps, size, refused } = lit(list, map)?;
    let slices = if kind == Kind::Sun { slices_in(rects, size) } else { rects.is_none().then(SmallVec::new) };
    let refused = refused.or(slices.is_none().then_some(Why::Twice));
    let each = |slice: &u8| maps.first + slice;
    let begun: SmallVec<[u8; SLICES]> = match &slices {
        Some(slices) if kind == Kind::Sun => slices.iter().map(each).collect(),
        _ => maps.each().collect(),
    };
    list.notes_the_lamps(|notes| {
        for &lamp in &begun {
            refused.into_iter().for_each(|why| notes.add(lamp, What::Refused(why)));
            notes.add(lamp, What::Begun(view));
        }
    });
    if refused.is_some() {
        return Some((None, SmallVec::new()));
    }
    if kind == Kind::Lamp {
        return Some((leaves_out(list, maps.first.into(), map as u64), SmallVec::new()));
    }
    let slice = usize::from(maps.first) - LAMPS;
    let side = size[0] as i32;
    let again = slices.iter().flatten().map(|&n| {
        let top = side * i32::from(n);
        let rect = RECT { left: 0, top, right: side, bottom: top + side };
        Some((Word::after_the_others(AGAIN + slice + usize::from(n))?, rect))
    });
    let again = again.collect::<Option<SlicesAgain>>()?;
    Some((leaves_out(list, WHOLE + slice / SLICES, map as u64), again))
}

pub(crate) fn filled(list: &HostList, map: This) {
    if let Some((_, maps)) = made_side(map).and_then(|(texture, _)| filled_maps(list, &texture)) {
        list.notes_the_lamps(|notes| maps.each().for_each(|lamp| notes.add(lamp, What::Refused(Why::Filled))));
    }
}

pub(in crate::host) fn read(list: &HostList, texture: &Arc<HostTexture>) {
    if list.is_noted()
        && asked()
        && let Some(maps) = kind_of(texture).and_then(|kind| maps_of(kind, texture))
    {
        list.notes_the_lamps(|notes| maps.each().for_each(|lamp| notes.add(lamp, What::Read)));
    }
}

pub(in crate::host) fn moved_by_us<'a>(list: &'a HostList, texture: &Arc<HostTexture>) -> Option<Once<'a>> {
    if !list.is_noted() || !asked() || kind_of(texture) != Some(Kind::Lamp) {
        return None;
    }
    leaves_out(list, maps_of(Kind::Lamp, texture)?.first.into(), Arc::as_ptr(texture) as u64)
}

pub(crate) fn launched<'a>(
    list: &'a HostList,
    stage: &Stage,
    stores: impl FnOnce() -> Vec<usize>,
    reads: impl FnOnce(Look, Tells<'_>) -> Result<(), Why>,
) -> Option<Once<'a>> {
    if stage.translated().stores_images {
        let stored = stores();
        if let ([map], true) = (stored.as_slice(), copies_a_map(stage)) {
            return made_with(list, (*map as This, None), Some(stage), true, reads);
        }
        stored.into_iter().for_each(|texture| filled(list, texture as This));
    }
    if sorts(stage) && Kind::ALL.into_iter().any(|kind| matches!(what_is_asked(kind), Asked::Keeps | Asked::Counts)) {
        let mut all = SmallVec::<[Reading; 12]>::new();
        let known = reads(Look::AtEveryByte, &mut |read| all.push(read));
        list.notes_the_lamps(|notes| {
            if let Err(why) = known {
                say(Kind::Lamp, Some(stage), why);
                notes.add(THE_SORTS, What::Refused(why));
            }
            all.iter().for_each(|&read| notes.add(THE_SORTS, What::Reads(read)));
        });
    }
    None
}

pub(crate) fn picks_only_what_to_draw(stage: &Stage) -> bool {
    super::hashed(&stage.shader.hash).is_some_and(picks_a_part)
}

fn picks_a_part(program: u64) -> bool {
    !is_a_sort(program) && SHADOWS.binary_search(&program).is_ok()
}

fn sorts(stage: &Stage) -> bool {
    super::hashed(&stage.shader.hash).is_some_and(is_a_sort)
}

fn is_a_sort(program: u64) -> bool {
    SORTS.contains(&program)
}

fn said_in_each(left_out: u64) -> u64 {
    let suns = (0..SUNS).filter_map(|sun| {
        const EVERY_SLICE: u64 = (1 << SLICES) - 1;
        let kept = left_out >> (LAMPS + sun * SLICES) & EVERY_SLICE;
        (kept != 0).then(|| 1 << (WHOLE + sun) | (!kept & EVERY_SLICE) << (AGAIN + sun * SLICES))
    });
    suns.fold(left_out, |said, sun| said | sun)
}

pub(super) fn words(at: u64, left_out: u64) -> impl Iterator<Item = D3D12_WRITEBUFFERIMMEDIATE_PARAMETER> {
    let words = if asked() { WORDS } else { 0 };
    let said = if words == 0 { 0 } else { said_in_each(left_out & holding()) };
    (0..words).map(move |word| D3D12_WRITEBUFFERIMMEDIATE_PARAMETER {
        Dest: at + super::WORD * (HELD_IN_ALL + word),
        Value: (said >> word) as u32 & 1,
    })
}

impl Word {
    fn after_the_others(place: usize) -> Option<Word> {
        Word::at((HELD_IN_ALL as usize + place) as u8)
    }
}

pub(super) const WORDS: u64 = (AGAIN + SUNS * SLICES) as u64;

#[cfg(test)]
pub(crate) mod for_test {
    use std::sync::{Mutex, OnceLock};

    pub(super) static COPIES: Mutex<Vec<u64>> = Mutex::new(Vec::new());
    pub(crate) static KEPT_WHATEVER_MOVES: OnceLock<()> = OnceLock::new();

    pub(crate) fn copies_a_map(program: &str) {
        super::super::super::lock(&COPIES).push(super::super::hashed(program).expect("a program's name"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_shadow_program_picks_by_a_number_is_which_part_to_draw_and_of_no_other_is_it_known() {
        assert!(picks_a_part(0xcb40948ad1aa5751) && picks_a_part(0x02b1ef85674293f7));
        assert!(!SORTS.into_iter().any(picks_a_part) && !picks_a_part(0x7842e2ce8ccd9280));
    }

    #[test]
    fn it_is_off_unless_it_is_asked_for() {
        assert_eq!([None, Some("0"), Some("")].map(asked_by), [Asked::Not; 3]);
        assert_eq!([Some("1"), Some(" on "), Some("count")].map(asked_by), [Asked::Keeps, Asked::Keeps, Asked::Counts]);
        let points = |value| asked_by(Some(value)).by_sight();
        assert_eq!([points("seen"), points("seen:6"), points("seen: 0.5")], [Some(1.5), Some(6.0), Some(0.5)]);
        assert_eq!(["seen:", "seen:0", "seen:-1", "seen:nan", "seem", "1"].map(points), [None; 6]);
    }

    #[test]
    fn a_draw_is_in_one_slice_of_the_sun_or_across_them() {
        let size = [2048, 8192];
        let of = |y: f32| slice_of([0.0, y, 2048.0, 2048.0], size);
        assert_eq!([0.0, 2048.0, 4096.0, 6144.0].map(of), [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!([-2048.0, 1024.0, 8192.0, f32::NAN].map(of), [None; 4]);
        let others = [[0.0, 0.0, 2048.0, 8192.0], [1.0, 0.0, 2048.0, 2048.0], [0.0, 0.0, 1024.0, 1024.0]];
        assert_eq!(others.map(|viewport| slice_of(viewport, size)), [None; 3]);
        let rect = |top: i32, bottom: i32| RECT { left: 0, top, right: 2048, bottom };
        let slices = |rects: Option<&[RECT]>| slices_in(rects, size).map(|slices| slices.to_vec());
        assert_eq!([slices(None), slices(Some(&[rect(0, 8192)]))], [const { [0, 1, 2, 3] }; 2].map(|all| Some(all.to_vec())));
        assert_eq!(slices(Some(&[rect(2048, 4096), rect(6144, 8192)])), Some(vec![1, 3]));
        assert_eq!(slices(Some(&[rect(0, 2048), rect(0, 100)])), None);
    }

    #[test]
    fn the_slices_that_are_drawn_again_are_cleared_alone_where_others_are_kept() {
        const FIRST: usize = LAMPS;
        let said = |kept: &[usize]| said_in_each(kept.iter().fold(0, |all, map| all | 1 << map));
        let bits = |bits: &[usize]| bits.iter().fold(0_u64, |all, bit| all | 1 << bit);
        assert_eq!([said(&[]), said(&[3])], [0, 1 << 3]);
        assert_eq!(said(&[FIRST + 1]), bits(&[FIRST + 1, WHOLE, AGAIN, AGAIN + 2, AGAIN + 3]));
        assert_eq!(said(&[FIRST, FIRST + 1, FIRST + 2, FIRST + 3]), bits(&[FIRST, FIRST + 1, FIRST + 2, FIRST + 3, WHOLE]));
        let second = [FIRST + 4, WHOLE + 1, AGAIN + 5, AGAIN + 6, AGAIN + 7];
        assert_eq!(said(&[FIRST + 4]), bits(&second), "the other map of the sun is cleared whole");
    }

    #[test]
    fn what_copies_a_map_is_among_the_programs_of_the_shadows() {
        assert!(COPIES.iter().all(|program| SHADOWS.contains(program)));
    }

    #[test]
    fn a_map_keeps_its_place_and_a_place_rests_before_another_takes_it() {
        let mut known = [const { None }; 2];
        let maps = [Arc::new(1), Arc::new(2), Arc::new(3)];
        assert_eq!([0, 1, 0].map(|map| place_of(&mut known, &maps[map], 0)), [Some(0), Some(1), Some(0)]);
        assert_eq!(place_of(&mut known, &maps[2], 0), None, "no place is left");
        assert_eq!((1..=RESTS_FOR).map(|now| place_of(&mut known, &maps[1], now)).max(), Some(Some(1)));
        assert_eq!(place_of(&mut known, &maps[2], RESTS_FOR), Some(0), "nobody drew the first for long enough");
        assert_eq!(place_of(&mut known, &maps[0], RESTS_FOR), None);
        let [_, second, third] = maps;
        drop(second);
        assert_eq!(place_of(&mut known, &Arc::new(4), RESTS_FOR + 1), None, "it may still be asked for by a list on its way");
        assert_eq!(place_of(&mut known, &third, RESTS_FOR + 1), Some(0));
    }

    #[test]
    fn a_note_said_a_moment_ago_is_not_said_again() {
        let mut notes = Notes::default();
        (0..3).for_each(|_| notes.add(1, What::Drawn));
        notes.add(2, What::Drawn);
        assert_eq!(notes.each.len(), 2);
    }

    #[test]
    fn what_comes_after_a_map_was_read_is_said_again() {
        let mut notes = Notes::default();
        let of_two = [What::Begun(0), What::Drawn, What::Drawn, What::Read, What::Read, What::Begun(0), What::Drawn, What::Read, What::Drawn];
        of_two.into_iter().for_each(|what| notes.add(1, what));
        let said: Vec<What> = notes.each.iter().map(|note| note.what).collect();
        assert_eq!(said, [of_two[0], of_two[1], of_two[3], of_two[5], of_two[6], of_two[7], of_two[8]]);
    }
}
