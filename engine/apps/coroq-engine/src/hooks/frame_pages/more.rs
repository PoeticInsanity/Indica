// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use coroq_hle::diag::turns::Turns;
use coroq_hle::middle_image;

const ASKING: &str = "COROQ_FRAME_PAGES";
const MOST: u32 = 512;

pub(in crate::hooks) const COUNT_READ: (usize, [u8; 6]) = (0x5C5_FF62, [0x8B, 0x05, 0xAC, 0x39, 0xCE, 0x04]);
pub(in crate::hooks) const ENOUGH_READ: (usize, [u8; 3]) = (0x5_C2D0, [0x83, 0xFD, ENOUGH]);
const ENOUGH: u8 = 2;

static TURNS: Turns = Turns::of(ASKING);
static LINE: OnceLock<Line> = OnceLock::new();

struct Line {
    at: usize,
    as_stock: u8,
    longer: AtomicBool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::hooks) enum More {
    HalfAsMany,
    Pages(u32),
}

impl More {
    fn asked(value: Option<&str>) -> Option<More> {
        match value?.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "off" | "false" | "no" => None,
            "1" | "on" | "true" | "yes" | "auto" => Some(More::HalfAsMany),
            pages => pages.parse().ok().map(More::Pages),
        }
    }

    fn over(self, stock: u32) -> Option<u32> {
        let pages = match self {
            More::HalfAsMany => stock.saturating_add(stock / 2),
            More::Pages(pages) => pages,
        };
        Some(pages.min(MOST)).filter(|pages| stock > 0 && *pages > stock)
    }
}

pub(in crate::hooks) fn wanted(base: usize) -> Option<More> {
    let more = More::asked(middle_image::given(ASKING).as_deref())?;
    let (rva, bytes) = COUNT_READ;
    let known = unsafe { same(base + rva, &bytes) };
    if !known {
        tracing::warn!(
            "the title's pages of constants: title+{rva:#x} does not read their number in this build; it keeps its own \
             ({ASKING})"
        );
    }
    known.then_some(more)
}

fn enough_as_stock(pages: u32, stock: u32) -> Option<u8> {
    u8::try_from(u32::from(ENOUGH) + pages - stock).ok().filter(|&enough| enough <= i8::MAX as u8)
}

unsafe fn same(at: usize, bytes: &[u8]) -> bool {
    unsafe { std::slice::from_raw_parts(at as *const u8, bytes.len()) == bytes }
}

pub(in crate::hooks) unsafe fn takes_turns(base: usize, pages: u32, stock: u32) {
    if !TURNS.takes_turns() {
        return;
    }
    let (rva, bytes) = ENOUGH_READ;
    match enough_as_stock(pages, stock).filter(|_| unsafe { same(base + rva, &bytes) }) {
        Some(as_stock) => {
            let at = base + rva + bytes.len() - 1;
            let _ = LINE.set(Line { at, as_stock, longer: AtomicBool::new(true) });
            tracing::info!(
                "the title's pages of constants: by turns, it finds one as if it had {stock} of them, only where {as_stock} \
                 others stand before a free one, instead of {ENOUGH} ({ASKING})"
            );
        }
        None => tracing::warn!(
            pages,
            "the title's pages of constants: they take no turns with this many or in this build: {pages} all along ({ASKING})"
        ),
    }
}

pub(in crate::hooks) fn picture() {
    let Some(line) = LINE.get() else { return };
    let longer = TURNS.on();
    if line.longer.swap(longer, Relaxed) == longer {
        return;
    }
    let enough = if longer { [line.as_stock, ENOUGH] } else { [ENOUGH, line.as_stock] };
    if let Err(e) = unsafe { coroq_loader::patch(line.at, &enough[..1], &enough[1..]) } {
        tracing::warn!("the title's pages of constants: their turn did not change: {e} ({ASKING})");
    }
}

pub(in crate::hooks) unsafe fn made(
    count: *mut u32, more: Option<More>, make: impl Fn() -> u64, turns: impl Fn(u32, u32),
) -> u64 {
    let stock = unsafe { count.read_unaligned() };
    let Some(pages) = more.and_then(|more| more.over(stock)) else { return make() };
    unsafe { count.write_unaligned(pages) };
    let done = make();
    unsafe { count.write_unaligned(stock) };
    if done as u8 == 0 {
        tracing::warn!(pages, "the title's pages of constants: no room for more than its own {stock} ({ASKING})");
        return make();
    }
    tracing::info!(
        pages,
        stock,
        "the title's pages of constants: more of them, so that the threads that record find one while the card still \
         reads those of the images before; what one thread may take at once stays counted on the title's number \
         ({ASKING}=1: half as many again, or a number up to {MOST}; off by default)"
    );
    turns(pages, stock);
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    fn made_with(stock: u32, more: Option<More>, room: u32) -> (u64, Vec<u32>, u32) {
        let mut count = stock;
        let at = &raw mut count;
        let (seen, turns) = (RefCell::new(Vec::new()), Cell::new(None));
        let make = || {
            let pages = unsafe { at.read() };
            seen.borrow_mut().push(pages);
            0xAB00 | u64::from(pages <= room)
        };
        let done = unsafe { made(at, more, make, |pages, stock| turns.set(Some((pages, stock)))) };
        let seen = seen.into_inner();
        let longer = (done as u8 == 1 && seen.len() == 1 && seen[0] > stock).then(|| (seen[0], stock));
        assert_eq!(turns.get(), longer, "turns only between more pages and the title's own number");
        (done, seen, count)
    }

    struct Pool {
        given_back: VecDeque<u32>,
        enough: usize,
        slept: Vec<(u32, u32)>,
    }

    impl Pool {
        fn of(pages: u32, enough: u8) -> Pool {
            Pool { given_back: vec![0; pages as usize].into(), enough: enough.into(), slept: Vec::new() }
        }

        fn takes(&mut self, drawn: u32) -> bool {
            let free = |image: &u32| *image <= drawn;
            let there = self.given_back.iter().skip(self.enough).any(free);
            if there {
                let first = self.given_back.iter().position(free).expect("one is free");
                self.given_back.remove(first);
            }
            there
        }

        fn sleeps(pages: u32, enough: u8) -> Vec<(u32, u32)> {
            let mut pool = Pool::of(pages, enough);
            let mut drawn = 0;
            for image in 1..=400u32 {
                let takes = 60 + image * 7919 % 47;
                for page in 0..takes {
                    while !pool.takes(drawn) {
                        pool.slept.push((image, page));
                        drawn += 1;
                        assert!(drawn < image, "the card has drawn all there is");
                    }
                }
                pool.given_back.extend(std::iter::repeat_n(image, takes as usize));
                drawn = drawn.max(image.saturating_sub(2 + image % 3 / 2));
            }
            pool.slept
        }
    }

    #[test]
    fn the_switch_reads_off_half_as_many_again_or_a_number() {
        for off in [None, Some(""), Some(" 0 "), Some("off"), Some("NO"), Some("many"), Some("-3")] {
            assert_eq!(More::asked(off), None, "{off:?}");
        }
        for half in ["1", "on", "Auto", " true "] {
            assert_eq!(More::asked(Some(half)), Some(More::HalfAsMany), "{half}");
        }
        assert_eq!(More::asked(Some("300")), Some(More::Pages(300)));
    }

    #[test]
    fn the_title_makes_more_pages_then_finds_its_own_number_again() {
        assert_eq!(made_with(216, Some(More::HalfAsMany), 9_999), (0xAB01, vec![324], 216));
        assert_eq!(made_with(216, Some(More::Pages(300)), 9_999), (0xAB01, vec![300], 216));
        assert_eq!(made_with(216, Some(More::Pages(70_000)), 9_999), (0xAB01, vec![MOST], 216));
        assert_eq!(made_with(400, Some(More::HalfAsMany), 9_999), (0xAB01, vec![MOST], 400));
    }

    #[test]
    fn in_the_other_turns_the_title_sleeps_where_it_would_with_its_own_number() {
        let as_stock = enough_as_stock(324, 216).expect("108 more");
        let pools = [(216, ENOUGH), (324, ENOUGH), (324, as_stock)];
        let [own, longer, other] = pools.map(|(pages, enough)| Pool::sleeps(pages, enough));
        let [slept, less] = [&own, &longer].map(|pool| pool.len());
        assert!(slept > 100 && less < slept / 4, "{slept} sleeps with 216 pages, {less} with 324");
        assert_eq!(other, own);
    }

    #[test]
    fn turns_are_refused_past_what_the_title_s_byte_holds() {
        let enough = [216, 324, 341, 342, 512].map(|pages| enough_as_stock(pages, 216));
        assert_eq!(enough, [Some(2), Some(110), Some(127), None, None]);
    }

    #[test]
    fn without_the_switch_or_for_no_more_than_it_has_the_title_makes_its_own() {
        for more in [None, Some(More::Pages(0)), Some(More::Pages(100)), Some(More::Pages(216))] {
            assert_eq!(made_with(216, more, 9_999), (0xAB01, vec![216], 216), "{more:?}");
        }
        for more in [None, Some(More::HalfAsMany), Some(More::Pages(300))] {
            assert_eq!(made_with(0, more, 9_999), (0xAB01, vec![0], 0), "{more:?}");
        }
        assert_eq!(made_with(600, Some(More::HalfAsMany), 9_999), (0xAB01, vec![600], 600));
    }

    #[test]
    fn without_room_for_more_the_title_makes_its_own_number() {
        assert_eq!(made_with(216, Some(More::HalfAsMany), 216), (0xAB01, vec![324, 216], 216));
        assert_eq!(made_with(216, Some(More::HalfAsMany), 100), (0xAB00, vec![324, 216], 216));
    }
}
