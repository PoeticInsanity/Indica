// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};

use coroq_hle::split_proof::{self, Cuts, PHASES, Place};

use super::{Part, base, phase_fields, sites};

const LIGHTING: usize = 0;
const P11: usize = 1;

const CUTS: [Cuts; PHASES] = [
    Cuts {
        phase: "lighting",
        first: sites::LIGHTING_BODY as u32,
        parts: &[
            (sites::LIGHTING_BODY as u32, "A1"),
            (sites::LIGHTING_A2_START as u32, "A2"),
            (sites::LIGHTING_B_START as u32, "B"),
            (sites::LIGHTING_C_START as u32, "C"),
        ],
        end: sites::LIGHTING_EPILOG as u32,
        last: sites::LIGHTING_BODY_END as u32,
    },
    Cuts {
        phase: "phase 11",
        first: sites::P11_BODY as u32,
        parts: &[(sites::P11_BODY as u32, "A"), (sites::P11_B_START as u32, "B")],
        end: sites::P11_CLEANUP as u32,
        last: sites::P11_BODY_END as u32,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Proof {
    Off,
    Orders,
    Times,
}

pub(super) fn asked(value: Option<&str>) -> Proof {
    match value.map(str::trim) {
        None | Some("" | "0" | "off") => Proof::Off,
        Some("times") => Proof::Times,
        Some(_) => Proof::Orders,
    }
}

const SHORTEST: u32 = 5;
const LENGTHS: u32 = 8;

struct Blocks {
    seed: u32,
    left: u32,
    block: u32,
}

impl Blocks {
    const fn new() -> Self {
        Self { seed: 0x9E37_79B9, left: 0, block: 0 }
    }

    fn next(&mut self) -> (u32, bool) {
        if self.left == 0 {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 17;
            self.seed ^= self.seed << 5;
            self.left = SHORTEST + self.seed % LENGTHS;
            self.block += 1;
        }
        self.left -= 1;
        (self.block, self.block.is_multiple_of(2))
    }
}

static BLOCKS: Mutex<Blocks> = Mutex::new(Blocks::new());
static FRAME: AtomicU32 = AtomicU32::new(0);
static BLOCK: AtomicU32 = AtomicU32::new(0);

pub(super) fn start(proof: Proof, placed: bool) {
    if proof == Proof::Off {
        return;
    }
    if !placed {
        tracing::warn!("split proof: nothing to compare, neither COROQ_LIGHTING_SPLIT=1 nor COROQ_P11_SPLIT=1 is in place");
        return;
    }
    if !split_proof::start(proof == Proof::Times, CUTS) {
        tracing::warn!("split proof: not started");
        return;
    }
    let longest = SHORTEST + LENGTHS - 1;
    if proof == Proof::Times {
        tracing::info!(
            "split proof: whole phases and their parts in turn, in blocks of {SHORTEST} to {longest} frames; the time each \
             call of the two phases' bodies takes, every 20 seconds (COROQ_SPLIT_PROOF=times)"
        );
    } else {
        tracing::info!(
            "split proof: whole phases and their parts in turn, in blocks of {SHORTEST} to {longest} frames; what each \
             command of the lighting phase and of phase 11 reads is compared between the two, with a verdict every 20 \
             seconds; slower than a normal run (COROQ_SPLIT_PROOF=1)"
        );
    }
}

pub(super) fn frame() -> bool {
    if !split_proof::on() {
        return true;
    }
    let (block, split) = BLOCKS.lock().unwrap_or_else(PoisonError::into_inner).next();
    FRAME.fetch_add(1, Ordering::Relaxed);
    BLOCK.store(block, Ordering::Relaxed);
    split
}

fn place_of(part: Part, tier: u8) -> (usize, usize, usize) {
    let of = usize::from(tier);
    match (part, tier) {
        (Part::LightA, _) => (LIGHTING, 0, of),
        (Part::LightA2, _) => (LIGHTING, 1, of),
        (Part::LightB, _) => (LIGHTING, of.min(4) / 2, of),
        (Part::LightC, _) => (LIGHTING, of - 1, of),
        (Part::P11A, _) => (P11, 0, 2),
        (Part::P11B, _) => (P11, 1, 2),
    }
}

fn whole_place(function: usize, id: u32) -> Option<(usize, usize, usize)> {
    match (function, id) {
        (sites::LIGHTING_PHASE, 1) => Some((LIGHTING, 0, 1)),
        (sites::P11_PHASE, 0x0B) => Some((P11, 0, 1)),
        _ => None,
    }
}

fn enter((phase, part, parts): (usize, usize, usize)) {
    let [frame, block] = [&FRAME, &BLOCK].map(|n| n.load(Ordering::Relaxed));
    split_proof::enter(Place { phase, part, parts, frame, block, image: base() });
}

pub(super) fn part_begins(part: Part, tier: u8) {
    if split_proof::on() {
        enter(place_of(part, tier));
    }
}

pub(super) fn phase_begins(phase: usize) {
    if split_proof::on() && phase != 0 {
        let (_, function, _, _, id) = unsafe { phase_fields(phase) };
        if let Some(place) = whole_place(function.wrapping_sub(base()), id) {
            enter(place);
        }
    }
}

pub(super) fn body(stack: usize) {
    split_proof::body(stack);
}

pub(super) fn leave() {
    split_proof::leave();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::title_image;

    #[test]
    fn the_proof_is_off_until_it_is_asked_for() {
        assert_eq!([None, Some("0"), Some(""), Some("off")].map(asked), [Proof::Off; 4]);
        assert_eq!([Some("1"), Some(" 1 "), Some("on")].map(asked), [Proof::Orders; 3]);
        assert_eq!(asked(Some("times")), Proof::Times);
        assert!(frame(), "without it every frame may be cut");
    }

    #[test]
    fn whole_and_split_blocks_take_turns_at_no_fixed_pace() {
        let mut blocks = Blocks::new();
        let frames: Vec<(u32, bool)> = (0..20_000).map(|_| blocks.next()).collect();
        let mut lengths = vec![0u32; 1 + blocks.block as usize];
        for &(block, split) in &frames {
            lengths[block as usize] += 1;
            assert_eq!(split, block % 2 == 0);
        }
        let whole = &lengths[1..lengths.len() - 1];
        assert!(whole.iter().all(|&l| (SHORTEST..SHORTEST + LENGTHS).contains(&l)));
        for length in SHORTEST..SHORTEST + LENGTHS {
            assert!(whole.iter().filter(|&&l| l == length).count() > whole.len() / 16, "{length}");
        }
        let split = frames.iter().filter(|f| f.1).count();
        assert!((9_000..11_000).contains(&split), "{split}");
    }

    #[test]
    fn each_part_has_its_place_in_the_order_of_the_title() {
        use Part::{LightA, LightA2, LightB, LightC, P11A, P11B};
        let lighting = |parts: &[Part], tier| parts.iter().map(|&p| place_of(p, tier)).collect::<Vec<_>>();
        assert_eq!(lighting(&[LightA, LightA2, LightB, LightC], 4), [(0, 0, 4), (0, 1, 4), (0, 2, 4), (0, 3, 4)]);
        assert_eq!(lighting(&[LightA, LightB, LightC], 3), [(0, 0, 3), (0, 1, 3), (0, 2, 3)]);
        assert_eq!(lighting(&[LightA, LightB], 2), [(0, 0, 2), (0, 1, 2)]);
        assert_eq!([P11A, P11B].map(|p| place_of(p, 0)), [(1, 0, 2), (1, 1, 2)]);
        assert_eq!(whole_place(sites::LIGHTING_PHASE, 1), Some((LIGHTING, 0, 1)));
        assert_eq!(whole_place(sites::P11_PHASE, 0x0B), Some((P11, 0, 1)));
        assert_eq!([whole_place(sites::P11_PHASE, 1), whole_place(sites::LIGHTING_BODY, 1)], [None; 2]);
    }

    #[test]
    fn the_bodies_end_where_the_padding_after_them_starts() {
        for (cuts, start) in [(&CUTS[LIGHTING], sites::LIGHTING_PHASE), (&CUTS[P11], sites::P11_PHASE)] {
            assert!(cuts.first < cuts.end && cuts.end < cuts.last && start < cuts.first as usize);
            assert!(cuts.parts.windows(2).all(|w| w[0].0 < w[1].0) && cuts.parts.iter().all(|p| p.0 < cuts.end));
        }
        title_image::assert_holds(sites::LIGHTING_BODY_END, &[0xCC; 4]);
        title_image::assert_holds(sites::P11_BODY_END - 1, &[0xC3, 0xCC, 0xCC]);
        assert_eq!(title_image::BUILD, sites::RETAIL);
    }
}
