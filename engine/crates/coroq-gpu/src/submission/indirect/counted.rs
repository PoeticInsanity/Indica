// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::{Mutex, MutexGuard};

use crate::host::middle::stands_where_read;
use crate::raytracing::rested::Place;
use crate::submission::frame;

const FRAMES: u64 = 1;
const RECORD: u64 = super::PART_STRIDE;

type Bytes = Range<u64>;
type Pass = (u64, Does);

#[derive(Debug)]
enum Does {
    Clears(&'static [Place]),
    Counts { cleared: &'static [Place], into: &'static [Place] },
}

const fn counts(into: &'static [Place]) -> Does {
    Does::Counts { cleared: into, into }
}

static PASSES: [Pass; 8] = [
    (0x3932_709b_61f0_74d0, Does::Clears(&[(1, 2)])),
    (0x5af5_bbc0_c326_7799, Does::Clears(&[(0, 0), (0, 1)])),
    (0xf9ed_5334_3e37_1f47, Does::Clears(&[(1, 0), (1, 1)])),
    (0x5e7c_d6d3_557a_6c35, counts(&[(1, 4)])),
    (0x2cc4_c197_ee29_e291, counts(&[(1, 4)])),
    (0xa14c_1da4_be7b_9837, counts(&[(1, 4)])),
    (0x0e90_505e_ff27_4aa4, counts(&[(1, 3), (1, 4)])),
    (0x9d1d_228b_02e5_6a96, Does::Counts { cleared: &[(1, 0), (1, 1)], into: &[(1, 1)] }),
];

static LAUNCHED: [u64; 15] = [
    0x03e3_e267_83a5_799b,
    0x0873_f80d_d84a_3c5c,
    0x09a7_3f5b_cb3e_e2e8,
    0x1f1f_bd86_759b_3da2,
    0x3499_2f2b_65a7_89a5,
    0x6d7f_e774_5ab9_c6d8,
    0x7168_dd78_1ca7_efb9,
    0x7188_3e40_620a_567a,
    0xb968_8048_2a17_f632,
    0xc418_3d3c_bee2_8e8e,
    0xcad2_edef_5ece_a3ba,
    0xd2b1_69b8_2f67_ec5b,
    0xdd41_1d22_d78b_3625,
    0xe4a9_f58e_3acf_cf7b,
    0xf41a_fb81_0c1e_29c6,
];

struct Numbers {
    at: Bytes,
    cleared: u64,
    by: u64,
    counted: Option<u64>,
    from: Vec<u64>,
}

#[derive(Default)]
struct Noted(Vec<Numbers>);

fn overlap(one: &Bytes, other: &Bytes) -> bool {
    one.start < other.end && other.start < one.end
}

fn lately(then: u64, now: u64) -> bool {
    now <= then + FRAMES
}

impl Noted {
    fn ran(&mut self, (program, does): &Pass, range: impl Fn(Place) -> Option<Bytes>, now: u64) {
        let found = |places: &[Place]| places.iter().map(|&at| range(at)).collect::<Option<Vec<_>>>();
        match does {
            Does::Clears(places) => places.iter().filter_map(|&at| range(at)).for_each(|at| self.clears(at, *program, now)),
            Does::Counts { cleared, into } => {
                let by = found(cleared).and_then(|all| all.iter().map(|at| self.cleared(at, now)).collect::<Option<Vec<_>>>());
                for at in into.iter().filter_map(|&at| range(at)) {
                    self.counts(&at, by.as_deref(), now);
                }
            }
        }
    }

    fn clears(&mut self, at: Bytes, by: u64, now: u64) {
        self.0.retain(|numbers| lately(numbers.cleared, now) && (numbers.at == at || !overlap(&numbers.at, &at)));
        match self.0.iter_mut().find(|numbers| numbers.at == at) {
            Some(numbers) => (numbers.cleared, numbers.by) = (now, by),
            None => self.0.push(Numbers { at, cleared: now, by, counted: None, from: Vec::new() }),
        }
    }

    fn cleared(&self, at: &Bytes, now: u64) -> Option<u64> {
        self.0.iter().find(|numbers| numbers.at == *at && lately(numbers.cleared, now)).map(|numbers| numbers.by)
    }

    fn counts(&mut self, at: &Bytes, by: Option<&[u64]>, now: u64) {
        let Some(by) = by else { return self.left_unwritten(at) };
        for numbers in self.0.iter_mut().filter(|numbers| numbers.at == *at) {
            numbers.counted = Some(now);
            numbers.from.clear();
            numbers.from.extend_from_slice(by);
        }
    }

    fn left_unwritten(&mut self, at: &Bytes) {
        self.0.retain(|numbers| !overlap(&numbers.at, at));
    }

    fn holds(&self, record: u64, now: u64) -> bool {
        self.stands(record, now, |_| true)
    }

    fn stands(&self, record: u64, now: u64, cleared_too: impl Fn(u64) -> bool) -> bool {
        let whole = |at: &Bytes| at.start <= record && record.saturating_add(RECORD) <= at.end;
        let counted = |numbers: &Numbers| whole(&numbers.at) && numbers.counted.is_some_and(|then| lately(then, now));
        self.0.iter().any(|numbers| counted(numbers) && numbers.from.iter().all(|&by| cleared_too(by)))
    }
}

fn noted() -> MutexGuard<'static, Noted> {
    static NOTED: Mutex<Noted> = Mutex::new(Noted(Vec::new()));
    NOTED.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn ran(program: u64, range: impl Fn(Place) -> Option<Bytes>) {
    if let Some(pass) = PASSES.iter().find(|(pass, _)| *pass == program) {
        noted().ran(pass, range, frame::current());
    }
}

pub(crate) fn left_unwritten(at: Option<Bytes>) {
    match at {
        Some(at) => noted().left_unwritten(&at),
        None => noted().0.clear(),
    }
}

pub(super) fn holds(program: u64, record: u64) -> bool {
    LAUNCHED.binary_search(&program).is_ok() && noted().holds(record, frame::current())
}

pub(super) fn holds_again(program: u64, record: u64) -> bool {
    let cleared_too = |by| stands_where_read(by, program);
    LAUNCHED.binary_search(&program).is_ok() && noted().stands(record, frame::current(), cleared_too)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raytracing::rested::{LIGHT, PASSES as RESTED};
    use crate::submission::indirect::{Bound, bounded};

    const LISTS: Bytes = 0x1000..0x1080;
    const RAYS: Bytes = 0x2000..0x2e00;
    const RAY_LISTS: Bytes = 0x3000..0x3020;

    fn does(program: u64) -> &'static Pass {
        PASSES.iter().find(|(pass, _)| *pass == program).expect("a pass")
    }

    fn tiles(noted: &mut Noted, program: u64, now: u64) {
        noted.ran(does(program), |at| [(1, 2), (1, 4)].contains(&at).then_some(LISTS), now);
    }

    const CLEARS: u64 = 0x3932_709b_61f0_74d0;
    const COUNTS: u64 = 0x5e7c_d6d3_557a_6c35;

    #[test]
    fn a_record_holds_once_a_known_pass_cleared_it_and_another_counted_in_it() {
        let mut noted = Noted::default();
        tiles(&mut noted, COUNTS, 7);
        assert!(!noted.holds(LISTS.start, 7), "counted over what nothing cleared");
        tiles(&mut noted, CLEARS, 7);
        assert!(!noted.holds(LISTS.start, 7), "cleared, and not known who counts in it");
        tiles(&mut noted, COUNTS, 7);
        for (record, holds) in [(0, true), (0x20, true), (0x74, true), (0x78, false), (0x80, false)] {
            assert_eq!(noted.holds(LISTS.start + record, 7), holds, "{record:#x}");
        }
        assert!(!noted.holds(LISTS.start - 4, 7));
        tiles(&mut noted, CLEARS, 8);
        assert!(noted.holds(LISTS.start, 8), "a launch recorded before the pass that counts for it, in the frame after");
        assert!(!noted.holds(LISTS.start, 9), "two frames after it was counted in");
    }

    #[test]
    fn a_record_holds_no_more_where_a_pass_left_out_would_have_written() {
        for (written, holds) in [
            (LISTS.start - 0x100..LISTS.start, true),
            (LISTS.end..LISTS.end + 0x100, true),
            (LISTS.start - 4..LISTS.start + 4, false),
            (LISTS.end - 4..LISTS.end + 4, false),
            (0..u64::MAX, false),
        ] {
            let mut noted = Noted::default();
            tiles(&mut noted, CLEARS, 7);
            tiles(&mut noted, COUNTS, 7);
            noted.left_unwritten(&written);
            assert_eq!(noted.holds(LISTS.start, 7), holds, "{written:x?}");
        }
    }

    #[test]
    fn what_is_counted_from_other_numbers_holds_only_where_these_were_cleared_too() {
        let (clears, counts) = (does(0xf9ed_5334_3e37_1f47), does(0x9d1d_228b_02e5_6a96));
        let cleared = |rays: Bytes| move |at: Place| Some(if at == (1, 0) { RAY_LISTS } else { rays.clone() });
        let counted = |at: Place| Some(if at == (1, 1) { RAY_LISTS } else { RAYS });
        for (rays, holds) in [(RAYS, true), (RAYS.start + 0x100..RAYS.end + 0x100, false)] {
            let mut noted = Noted::default();
            noted.ran(clears, cleared(rays.clone()), 7);
            noted.ran(counts, counted, 7);
            assert_eq!(noted.holds(RAY_LISTS.start, 7), holds, "{rays:x?}");
            assert!(!noted.holds(rays.start, 7), "the numbers of the rays start no launch");
        }
        let mut noted = Noted::default();
        noted.ran(clears, |at| (at == (1, 0)).then_some(RAY_LISTS), 7);
        noted.ran(counts, |at| (at == (1, 1)).then_some(RAY_LISTS), 7);
        assert!(!noted.holds(RAY_LISTS.start, 7), "where the rays are counted is not known");
    }

    #[test]
    fn a_record_stands_in_an_image_drawn_again_only_where_all_that_cleared_it_does() {
        let (clears, counts) = (0xf9ed_5334_3e37_1f47, 0x9d1d_228b_02e5_6a96);
        let mut noted = Noted::default();
        tiles(&mut noted, CLEARS, 7);
        tiles(&mut noted, COUNTS, 7);
        noted.ran(does(clears), |at| Some(if at == (1, 0) { RAY_LISTS } else { RAYS }), 7);
        noted.ran(does(counts), |at| Some(if at == (1, 1) { RAY_LISTS } else { RAYS }), 7);
        for (record, by) in [(LISTS.start, CLEARS), (RAY_LISTS.start, clears)] {
            assert!(noted.stands(record, 7, |pass| pass == by), "{by:016x}");
            assert!(!noted.stands(record, 7, |pass| pass != by), "without {by:016x}");
        }
        assert!(!noted.stands(LISTS.start, 9, |_| true), "two frames after it was counted in");
    }

    #[test]
    fn what_is_noted_stays_as_long_as_it_serves() {
        let mut noted = Noted::default();
        for frame in 0..100 {
            let at = 0x1000 * (frame + 1)..0x1000 * (frame + 1) + 0x80;
            noted.ran(does(CLEARS), |_| Some(at.clone()), frame);
        }
        assert_eq!(noted.0.len(), 1 + FRAMES as usize);
        noted.ran(does(CLEARS), |_| Some(0x6_4040..0x6_40c0), 99);
        assert_eq!(noted.0.iter().filter(|numbers| overlap(&numbers.at, &(0x6_4000..0x6_5000))).count(), 1);
    }

    #[test]
    fn the_launches_that_hold_are_none_of_the_light_at_rest_and_are_bounded_by_nothing_else() {
        assert!(LAUNCHED.is_sorted());
        for program in LAUNCHED {
            assert_eq!(bounded(&format!("{program:016x}")), None::<Bound>, "{program:016x}");
        }
        let known = |program: u64| LAUNCHED.contains(&program) || PASSES.iter().any(|(pass, _)| *pass == program);
        let mut light = RESTED.iter().filter(|pass| std::ptr::eq(pass.chain(), &LIGHT));
        assert!(light.all(|pass| !known(pass.program)));
    }
}
