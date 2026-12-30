// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use smallvec::SmallVec;

use super::{Asked, IMAGES, Kind, MAPS, Note, Notes, Place, Reading, SWITCHES, THE_SORTS, TURNS, What, Why, is_a_sort, what_is_asked};
use crate::host::FastSet;
use crate::host::deferred::Stored;
use crate::presentation::between::Patch;
use crate::presentation::between::going::Goings;

const WHYS: usize = Why::ALL.len();
const REACHES_AT_MOST: u64 = 1 << 20;
const EVERY_MAP: u64 = (1 << MAPS) - 1;
const LOOKED_AT_EVERY: u64 = 128;
const FAR: [f32; 4] = [1.5, 3.0, 6.0, 12.0];

struct Counts {
    judged: AtomicU64,
    there: AtomicU64,
    kept: AtomicU64,
    refused: [AtomicU64; WHYS],
    far: [AtomicU64; FAR.len() + 1],
    by_all: AtomicU64,
}

static COUNTS: [Counts; 2] = [const {
    Counts {
        judged: AtomicU64::new(0),
        there: AtomicU64::new(0),
        kept: AtomicU64::new(0),
        refused: [const { AtomicU64::new(0) }; WHYS],
        far: [const { AtomicU64::new(0) }; FAR.len() + 1],
        by_all: AtomicU64::new(0),
    }
}; 2];
static READ: AtomicU64 = AtomicU64::new(0);
static TIME: AtomicU64 = AtomicU64::new(0);

pub(in crate::host::middle) struct Lamps {
    notes: Vec<Note>,
    onto: FastSet<usize>,
    on: u64,
    there: u64,
    refused: [u64; WHYS],
    sorted: u64,
    reads: Vec<(Place, u8)>,
    not_all_said: u64,
    far: [AtomicU32; MAPS],
    nobody_sees: [Option<f32>; 2],
}

impl Default for Lamps {
    fn default() -> Lamps {
        Lamps {
            notes: Vec::new(),
            onto: FastSet::default(),
            on: 0,
            there: 0,
            refused: [0; WHYS],
            sorted: 0,
            reads: Vec::new(),
            not_all_said: 0,
            far: [const { AtomicU32::new(0) }; MAPS],
            nobody_sees: Kind::ALL.map(|kind| what_is_asked(kind).by_sight()),
        }
    }
}

struct Reached {
    by: Vec<(u64, u64)>,
}

impl Reached {
    fn of(stored: impl Iterator<Item = Place>) -> Reached {
        let mut by: Vec<Place> = stored.collect();
        by.sort_unstable();
        by.iter_mut().fold(0, |furthest: u64, (_, to)| {
            *to = furthest.max(*to);
            *to
        });
        Reached { by }
    }

    fn meets(&self, (from, to): Place) -> bool {
        let before = self.by.partition_point(|&(start, _)| start < to);
        before.checked_sub(1).is_some_and(|last| self.by[last].1 > from)
    }
}

fn place_of(stored: &Stored) -> Place {
    (stored.from, if stored.sized { stored.to } else { stored.from + REACHES_AT_MOST })
}

fn written_by(stored: &[Stored], places: impl Iterator<Item = Place>) -> BTreeSet<u64> {
    let onto = |(from, to): Place| {
        let meets = move |stored: &&Stored| place_of(stored).0 < to && place_of(stored).1 > from;
        stored.iter().filter(meets).map(|stored| stored.program)
    };
    places.flat_map(onto).filter(|&program| !is_a_sort(program)).collect()
}

fn say(programs: &BTreeSet<u64>) {
    static SAID: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());
    let mut said = crate::host::middle::lock(&SAID);
    for &program in programs.iter().filter(|&&program| said.insert(program)) {
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: a lamp is drawn again as what goes in it is written by {program:016x}, or by a copy where \
             that is 0 ({}, said once for each program)",
            SWITCHES[0]
        );
    }
}

fn end(patch: &Patch) -> u64 {
    patch.at + patch.now.len() as u64
}

fn goes_on(patch: &Patch, (from, to): Place) -> bool {
    let (from, to) = (from.max(patch.at), to.min(end(patch)));
    if from >= to {
        return false;
    }
    let part = (from - patch.at) as usize..(to - patch.at) as usize;
    patch.stays() || patch.was[part.clone()] != patch.now[part]
}

fn moved(reads: &[(Place, u8)], patches: &[Patch]) -> u64 {
    let (mut first, mut moved) = (0, 0);
    for &(place, lamp) in reads {
        while patches.get(first).is_some_and(|patch| end(patch) <= place.0) {
            first += 1;
        }
        if moved >> lamp & 1 == 0 {
            let there = patches[first..].iter().take_while(|patch| patch.at < place.1);
            moved |= u64::from({ there }.any(|patch| goes_on(patch, place))) << lamp;
        }
    }
    moved
}

impl Lamps {
    pub(in crate::host::middle) fn takes(&mut self, notes: &Notes) {
        self.notes.extend_from_slice(&notes.each);
        self.onto.extend(&notes.onto);
    }

    fn refuse(&mut self, lamps: u64, why: Why) {
        let counts = Kind::ALL.into_iter().filter(|&kind| what_is_asked(kind) == Asked::Counts).fold(0, |all, kind| all | kind.maps());
        let known = self.refused.iter().fold(0, |all, lamps| all | lamps) & !counts;
        self.refused[why as usize] |= lamps & !known;
    }

    fn stand(&self) -> u64 {
        self.refused.iter().fold(self.there & self.on, |left, refused| left & !refused)
    }

    fn by_sight(&self) -> u64 {
        let of = |kind: Kind| self.nobody_sees[kind as usize].map_or(0, |_| kind.maps());
        Kind::ALL.into_iter().fold(0, |all, kind| all | of(kind))
    }

    pub(in crate::host::middle) fn looks_at_what_goes_on(&self) -> bool {
        self.stand() & self.by_sight() != 0
    }

    pub(in crate::host::middle) fn judge(&mut self, stored: &[Stored]) {
        IMAGES.fetch_add(1, Relaxed);
        if self.notes.is_empty() {
            return;
        }
        let since = Instant::now();
        let on = |kind: &Kind| what_is_asked(*kind) != Asked::Not && TURNS[*kind as usize].on_in_flight();
        self.on = Kind::ALL.into_iter().filter(on).fold(0, |all, kind| all | kind.maps());
        let by_sight = self.by_sight();
        let (mut read, mut begun) = (0_u64, SmallVec::<[(u8, u64); 32]>::new());
        for Note { lamp, what } in std::mem::take(&mut self.notes) {
            let of = 1 << lamp;
            match what {
                What::Reads(Reading::Bytes(place)) => self.reads.push((place, lamp)),
                What::Reads(Reading::Map(map)) if self.onto.contains(&map) => self.refuse(of, Why::Anew),
                What::Reads(Reading::Map(_)) => {}
                What::Reads(Reading::NotAllSaid) => self.not_all_said |= of,
                What::Refused(why) => self.refuse(of, why),
                What::Read => read |= of & self.there,
                What::Drawn | What::Begun(_) if read & of != 0 => self.refuse(of, Why::Twice),
                What::Begun(view) if begun.contains(&(lamp, view)) => self.refuse(of, Why::Twice),
                What::Begun(view) => begun.push((lamp, view)),
                What::Drawn => {}
            }
            if matches!(what, What::Drawn | What::Begun(_)) {
                self.there |= of;
            }
        }
        self.reads.sort_unstable();
        self.reads.dedup();
        let by = |sorts: bool| Reached::of(stored.iter().filter(|stored| is_a_sort(stored.program) == sorts).map(place_of));
        let (by_the_card, by_the_sorts) = (by(false), by(true));
        let mut written = 0;
        for &(place, lamp) in self.reads.iter().filter(|(_, lamp)| by_sight >> lamp & 1 == 0) {
            written |= u64::from(by_the_card.meets(place)) << lamp;
            self.sorted |= u64::from(by_the_sorts.meets(place)) << lamp;
        }
        if written != 0 && what_is_asked(Kind::Lamp) == Asked::Counts && IMAGES.load(Relaxed) % LOOKED_AT_EVERY == 0 {
            say(&written_by(stored, self.reads.iter().map(|&(place, _)| place).filter(|&place| by_the_card.meets(place))));
        }
        self.refuse(written & EVERY_MAP, Why::Written);
        let sorts = 1 << THE_SORTS;
        let is_told = self.reads.iter().any(|&(_, lamp)| lamp == THE_SORTS);
        if !is_told || (written | self.refused.iter().fold(0, |all, lamps| all | lamps)) & sorts != 0 {
            self.refuse(self.sorted & EVERY_MAP, Why::Sorted);
        }
        READ.fetch_add(self.reads.len() as u64, Relaxed);
        TIME.fetch_add(since.elapsed().as_nanos() as u64, Relaxed);
    }

    fn goes_on(&self, patches: &[&[Patch]]) -> [u64; 2] {
        let moved = patches.iter().fold(0, |all, patches| all | moved(&self.reads, patches));
        [moved & EVERY_MAP, if moved >> THE_SORTS & 1 != 0 { self.sorted & EVERY_MAP } else { 0 }]
    }

    fn nobody_sees(&self, maps: u64, goings: Option<&Goings>) -> u64 {
        let Some(goings) = goings.filter(|_| maps != 0) else { return 0 };
        let of_all = if maps & self.not_all_said != 0 { goings.furthest_of_a_lot() } else { 0.0 };
        let mut far: [f32; MAPS] = std::array::from_fn(|lamp| if self.not_all_said >> lamp & 1 != 0 { of_all } else { 0.0 });
        for &(place, lamp) in self.reads.iter().filter(|(_, lamp)| maps >> lamp & 1 != 0) {
            let far = &mut far[usize::from(lamp)];
            if *far != f32::INFINITY {
                *far = goings.furthest(place).max(*far);
            }
        }
        let mut kept = 0;
        for (lamp, far) in (0..).zip(far).filter(|(lamp, _)| maps >> lamp & 1 != 0) {
            self.far[usize::from(lamp)].fetch_max(far.to_bits(), Relaxed);
            let nobody_sees = self.nobody_sees[Kind::of(lamp) as usize].is_some_and(|points| far <= points);
            kept |= u64::from(nobody_sees) << lamp;
        }
        kept
    }

    pub(in crate::host::middle) fn kept(&self, patches: &[&[Patch]], goings: Option<&Goings>) -> u64 {
        if self.stand() == 0 {
            return 0;
        }
        #[cfg(test)]
        if super::for_test::KEPT_WHATEVER_MOVES.get().is_some() {
            return self.stand();
        }
        let since = Instant::now();
        let (stand, by_sight) = (self.stand(), self.by_sight());
        let [moved, sorted] = if stand & !by_sight != 0 { self.goes_on(patches) } else { [0; 2] };
        let kept = stand & !by_sight & !moved & !sorted | self.nobody_sees(stand & by_sight, goings);
        TIME.fetch_add(since.elapsed().as_nanos() as u64, Relaxed);
        kept
    }

    pub(in crate::host::middle) fn count(&self, kept: u64) {
        for (kind, counts) in Kind::ALL.into_iter().zip(&COUNTS).filter(|(kind, _)| self.on & kind.maps() != 0) {
            let there = self.there & kind.maps();
            let many = |count: &AtomicU64, maps: u64| _ = count.fetch_add((maps & there).count_ones().into(), Relaxed);
            counts.judged.fetch_add(1, Relaxed);
            many(&counts.there, there);
            many(&counts.kept, kept);
            counts.refused.iter().zip(self.refused).for_each(|(count, maps)| many(count, maps));
            let (stand, by_sight) = (self.stand() & there, self.by_sight());
            let far = |lamp: usize| f32::from_bits(self.far[lamp].load(Relaxed));
            let untold = (0..MAPS).filter(|&lamp| stand & by_sight & !kept & 1 << lamp != 0 && far(lamp) == f32::INFINITY);
            let untold = untold.fold(0, |all, lamp| all | 1 << lamp);
            many(&counts.refused[Why::Untold as usize], untold);
            many(&counts.by_all, stand & by_sight & self.not_all_said);
            many(&counts.refused[Why::Moves as usize], stand & !kept & !untold);
            for lamp in (0..MAPS).filter(|&lamp| stand & by_sight & !untold & 1 << lamp != 0) {
                let under = FAR.iter().position(|&points| far(lamp) <= points).unwrap_or(FAR.len());
                counts.far[under].fetch_add(1, Relaxed);
            }
        }
    }
}

fn told(kind: Kind) -> Option<String> {
    let counts = &COUNTS[kind as usize];
    let asked = Some(what_is_asked(kind)).filter(|&asked| asked != Asked::Not)?;
    let [images, there, kept] = [&counts.judged, &counts.there, &counts.kept].map(|count| count.swap(0, Relaxed));
    let refused = counts.refused.each_ref().map(|count| count.swap(0, Relaxed));
    let far = counts.far.each_ref().map(|count| count.swap(0, Relaxed));
    let by_all = counts.by_all.swap(0, Relaxed);
    let each = Why::ALL.into_iter().zip(refused).filter(|(_, count)| *count > 0);
    let each: Vec<String> = each.map(|(why, count)| format!("{count} as {}", why.said())).collect();
    let goes = far.iter().zip(FAR.map(|points| format!("under {points} points")).into_iter().chain(["further".to_owned()]));
    let goes: Vec<String> = goes.filter(|(count, _)| **count > 0).map(|(count, points)| format!("{count} {points}")).collect();
    Some(format!(
        "; the shadows of {kept} of {there} {} {}kept as the title's image drew them, in {images} images, {} drawn again{}{}{}{}",
        if kind == Kind::Lamp { "lamps" } else { "slices of the sun" },
        if asked == Asked::Counts { "to be " } else { "" },
        there.saturating_sub(kept),
        if each.is_empty() { String::new() } else { format!(": {}", each.join(", ")) },
        if goes.is_empty() { String::new() } else { format!(", what goes on in each: {}", goes.join(", ")) },
        if by_all == 0 { String::new() } else { format!(", {by_all} by all that goes on, as a program there says not all it reads") },
        if kind == Kind::Sun { format!(" ({})", SWITCHES[Kind::Sun as usize]) } else { String::new() }
    ))
}

pub(in crate::host::middle) fn taken() -> String {
    let each: String = Kind::ALL.into_iter().filter_map(told).collect();
    if each.is_empty() {
        return each;
    }
    let images = IMAGES.load(Relaxed);
    static LAST: AtomicU64 = AtomicU64::new(0);
    let of = images.saturating_sub(LAST.swap(images, Relaxed)).max(1) as f64;
    let [read, time] = [&READ, &TIME].map(|count| count.swap(0, Relaxed) as f64);
    format!(
        "{each}; {:.0} places they read an image, looked at in {:.0} microseconds ({})",
        read / of,
        time / 1e3 / of,
        SWITCHES[0]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::between::going::Going;

    const LAMP: u8 = 3;
    const OTHER: u8 = 5;
    const A_SORT: u64 = super::super::SORTS[0];

    fn patch(at: u64, was: &[u8], now: &[u8]) -> Patch {
        Patch { at, was: was.into(), now: now.into() }
    }

    fn stored(from: u64, to: u64, program: u64) -> Stored {
        Stored { from, to, once: false, begins: false, sized: true, program }
    }

    fn judged(notes: &[(u8, What)], card: &[Stored]) -> Lamps {
        let mut lamps = Lamps::default();
        lamps.notes.extend(notes.iter().map(|&(lamp, what)| Note { lamp, what }));
        lamps.judge(card);
        lamps.on = EVERY_MAP;
        lamps
    }

    fn bytes(lamp: u8, place: Place) -> (u8, What) {
        (lamp, What::Reads(Reading::Bytes(place)))
    }

    fn drawn(lamp: u8, reads: Place) -> [(u8, What); 3] {
        [(lamp, What::Begun(0)), bytes(lamp, reads), (lamp, What::Drawn)]
    }

    fn two() -> Vec<(u8, What)> {
        [drawn(LAMP, (64, 128)), drawn(OTHER, (256, 320))].concat()
    }

    const BOTH: u64 = 1 << LAMP | 1 << OTHER;

    #[test]
    fn only_the_lamp_something_goes_on_in_is_drawn_again() {
        let lamps = judged(&two(), &[]);
        assert_eq!(lamps.kept(&[], None), BOTH);
        assert_eq!(lamps.kept(&[&[patch(100, &[1, 2], &[1, 3])]], None), 1 << OTHER);
        assert_eq!(lamps.kept(&[&[], &[patch(256, &[0; 4], &[1; 4])]], None), 1 << LAMP, "turned in the title's image already");
        assert_eq!(lamps.kept(&[&[patch(0, &[0; 512], &[1; 512])]], None), 0);
    }

    #[test]
    fn what_is_written_over_with_the_same_goes_on_nowhere() {
        let lamps = judged(&two(), &[]);
        assert_eq!(lamps.kept(&[&[patch(100, &[1, 2], &[1, 2])]], None), BOTH);
        let beside = [patch(126, &[7, 7, 1, 2], &[7, 7, 3, 4]), patch(320, &[1], &[2])];
        assert_eq!(lamps.kept(&[&beside], None), BOTH, "it changes beside what they read");
        assert_eq!(lamps.kept(&[&[patch(100, &[], &[1, 2])]], None), 1 << OTHER, "what it was is not known");
    }

    #[test]
    fn a_long_place_is_looked_at_whole_after_a_short_one_that_ends_later() {
        let notes = [drawn(LAMP, (0, 1000)), drawn(OTHER, (900, 910))].concat();
        let lamps = judged(&notes, &[]);
        let patches = [patch(10, &[1], &[1]), patch(905, &[1], &[2]), patch(990, &[1], &[2])];
        assert_eq!(lamps.kept(&[&patches], None), 0);
        assert_eq!(lamps.kept(&[&patches[..1]], None), BOTH);
        assert_eq!(lamps.kept(&[&patches[2..]], None), 1 << OTHER);
    }

    #[test]
    fn a_lamp_that_reads_what_the_card_writes_is_drawn_again() {
        let long_before = stored(0, 300, 7);
        assert_eq!(judged(&two(), &[long_before]).kept(&[], None), 0);
        assert_eq!(judged(&two(), &[stored(0, 64, 7), stored(260, 261, 7), stored(320, 400, 7)]).kept(&[], None), 1 << LAMP);
        let by = [stored(0, 64, 7), stored(260, 261, 8), stored(262, 270, A_SORT), stored(320, 400, 9)];
        assert_eq!(written_by(&by, [(64, 128), (256, 320)].into_iter()), BTreeSet::from([8]));
        let of_no_size = Stored { sized: false, ..stored(130, 134, 7) };
        assert_eq!(judged(&two(), &[of_no_size]).kept(&[], None), 1 << LAMP, "how far it writes is not known");
    }

    #[test]
    fn what_is_sorted_the_same_is_kept_and_what_the_sort_reads_is_looked_at_too() {
        let card = [stored(100, 110, A_SORT)];
        let sorts = |what| [two(), vec![(THE_SORTS, what)]].concat();
        let known = judged(&sorts(What::Reads(Reading::Bytes((512, 576)))), &card);
        assert_eq!(known.kept(&[], None), BOTH);
        assert_eq!(known.kept(&[&[patch(520, &[1], &[2])]], None), 1 << OTHER);
        let read_by_neither = judged(&sorts(What::Reads(Reading::Bytes((512, 576)))), &[stored(700, 710, A_SORT)]);
        assert_eq!(read_by_neither.kept(&[&[patch(520, &[1], &[2])]], None), BOTH);
        assert_eq!(judged(&sorts(What::Refused(Why::Unread)), &card).kept(&[], None), 1 << OTHER);
        assert_eq!(judged(&two(), &card).kept(&[], None), 1 << OTHER, "nobody said what the sort reads");
        let written = [card[0], stored(512, 513, 7)];
        assert_eq!(judged(&sorts(What::Reads(Reading::Bytes((512, 576)))), &written).kept(&[], None), 1 << OTHER);
    }

    #[test]
    fn a_lamp_in_doubt_is_drawn_again_whatever_moves() {
        for why in Why::ALL {
            let notes = [two(), vec![(LAMP, What::Refused(why))]].concat();
            assert_eq!(judged(&notes, &[]).kept(&[], None), 1 << OTHER, "{why:?}");
        }
    }

    #[test]
    fn a_map_two_lamps_share_one_after_the_other_is_drawn_again() {
        let begun_again = [two(), vec![(LAMP, What::Begun(0))]].concat();
        assert_eq!(judged(&begun_again, &[]).kept(&[], None), 1 << OTHER);
        let another_face = [two(), vec![(LAMP, What::Begun(1)), (LAMP, What::Drawn)]].concat();
        assert_eq!(judged(&another_face, &[]).kept(&[], None), BOTH);
        let read_then_drawn = [two(), vec![(LAMP, What::Read), (LAMP, What::Drawn)]].concat();
        assert_eq!(judged(&read_then_drawn, &[]).kept(&[], None), 1 << OTHER);
        let read_before = [vec![(LAMP, What::Read)], two()].concat();
        assert_eq!(judged(&read_before, &[]).kept(&[], None), BOTH, "the title's image left it as it is by then");
    }

    #[test]
    fn a_lamp_that_begins_with_a_map_drawn_in_the_same_image_is_drawn_again() {
        let begins_with = |map| [two(), vec![(LAMP, What::Reads(Reading::Map(map)))]].concat();
        let mut lamps = Lamps::default();
        lamps.takes(&Notes { each: Vec::new(), onto: vec![7] });
        lamps.notes.extend(begins_with(7).into_iter().map(|(lamp, what)| Note { lamp, what }));
        lamps.judge(&[]);
        lamps.on = EVERY_MAP;
        assert_eq!(lamps.kept(&[], None), 1 << OTHER);
        assert_eq!(judged(&begins_with(7), &[]).kept(&[], None), BOTH, "nobody drew it in this image");
    }

    fn going(from: u64, to: u64, points: f32) -> Going {
        Going { from, to, points, of_a_lot: false }
    }

    fn by_sight(notes: &[(u8, What)], card: &[Stored]) -> Lamps {
        let mut lamps = Lamps { nobody_sees: [Some(1.5); 2], ..Lamps::default() };
        lamps.notes.extend(notes.iter().map(|&(lamp, what)| Note { lamp, what }));
        lamps.judge(card);
        lamps.on = EVERY_MAP;
        lamps
    }

    #[test]
    fn what_nobody_sees_go_on_leaves_a_lamp_as_it_was() {
        let lamps = by_sight(&two(), &[stored(0, 300, 7)]);
        let changed = [patch(64, &[1; 256], &[2; 256])];
        let kept = |goings: &[Going]| lamps.kept(&[&changed], Some(&Goings::of(goings.to_vec())));
        assert_eq!(kept(&[]), BOTH, "all that changes is known to go nowhere");
        assert_eq!(kept(&[going(100, 110, 1.4), going(300, 310, 1.6)]), 1 << LAMP);
        assert_eq!(kept(&[going(0, 1000, 0.1), going(70, 71, f32::INFINITY)]), 1 << OTHER, "how far it goes is not known");
        assert_eq!(kept(&[going(128, 256, 9.0), going(320, 400, 9.0)]), BOTH, "neither reads it");
        assert_eq!(lamps.kept(&[&changed], None), 0, "nobody could tell what goes on");
    }

    #[test]
    fn a_slice_of_the_sun_is_kept_beside_one_something_goes_on_in() {
        let [near, far] = [super::super::LAMPS as u8, super::super::LAMPS as u8 + 3];
        let lamps = by_sight(&[drawn(near, (64, 128)), drawn(far, (256, 320))].concat(), &[]);
        assert!(lamps.looks_at_what_goes_on());
        assert_eq!(lamps.kept(&[], Some(&Goings::of(vec![going(64, 128, 40.0), going(256, 320, 0.2)]))), 1 << far);
    }

    #[test]
    fn a_map_that_says_not_all_it_reads_goes_with_the_lots() {
        let notes = [two(), vec![(LAMP, What::Reads(Reading::NotAllSaid))]].concat();
        let lamps = by_sight(&notes, &[]);
        let of_a_lot = |points| Goings::of(vec![Going { of_a_lot: true, ..going(900, 910, points) }]);
        assert_eq!([0.5, 2.0].map(|points| lamps.kept(&[], Some(&of_a_lot(points)))), [BOTH, 1 << OTHER]);
        let alone = Goings::of(vec![going(900, 910, 2.0)]);
        assert_eq!(lamps.kept(&[], Some(&alone)), BOTH, "it would have said that it reads it");
    }

    #[test]
    fn a_map_in_doubt_is_drawn_again_by_sight_too() {
        for why in Why::ALL {
            let notes = [two(), vec![(LAMP, What::Refused(why))]].concat();
            assert_eq!(by_sight(&notes, &[]).kept(&[], Some(&Goings::default())), 1 << OTHER, "{why:?}");
        }
    }

    #[test]
    fn a_lamp_nobody_drew_is_not_kept() {
        assert_eq!(judged(&[bytes(LAMP, (0, 4)), (LAMP, What::Read)], &[]).kept(&[], None), 0);
        let mut off = judged(&two(), &[]);
        off.on = 0;
        assert_eq!(off.kept(&[], None), 0, "not its turn");
    }
}
