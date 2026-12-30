// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::diag::turns::Turns;
use crate::memory::fed_heap::frame_pages;
use crate::memory::shadow::wide_scoped_for_itself;
use crate::presentation::middle_image;

pub(super) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_READS_SPREAD";
const EACH: usize = if cfg!(test) { 16 } else { 256 };

static SPREAD: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) type Pieces = Vec<(usize, usize, usize)>;

fn wanted() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| middle_image::brings(SWITCH)) && TURNS.on()
}

pub(super) fn from_the_card(left: &mut Pieces) {
    let of_the_card = |left: &mut Pieces| {
        if let Some(mut card) = frame_pages::read_together() {
            card.read_all(left);
        }
    };
    if left.len() <= EACH || !wanted() {
        return of_the_card(left);
    }
    SPREAD[0].fetch_add(1, Relaxed);
    SPREAD[1].fetch_add(left.len() as u64, Relaxed);
    *left = spread(left, of_the_card);
}

fn spread(left: &Pieces, of_the_card: impl Fn(&mut Pieces) + Sync) -> Pieces {
    let mut parts: Vec<Pieces> = left.chunks(EACH).map(<[_]>::to_vec).collect();
    let of_the_card = &of_the_card;
    wide_scoped_for_itself(parts.iter_mut().map(|part| Box::new(move || of_the_card(part)) as Box<dyn FnOnce() + Send + '_>).collect());
    parts.concat()
}

pub(super) fn taken(images: u64) -> String {
    match SPREAD.each_ref().map(|count| count.swap(0, Relaxed)) {
        [0, _] => String::new(),
        all => {
            let [times, pieces] = all.map(|count| count as f64 / images.max(1) as f64);
            format!("; {pieces:.0} pieces an image read by several threads at once, {times:.1} times ({SWITCH})")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_piece_is_read_once_whoever_reads_it_and_what_is_left_keeps_its_order() {
        let from: Vec<u64> = (0..1_000).map(|n| n * 7).collect();
        let mut to = vec![0u64; from.len()];
        let pieces: Pieces = from.iter().zip(&mut to).map(|(from, to)| (&raw mut *to as usize, &raw const *from as usize, 8)).collect();
        let on_the_card = |&(_, from, _): &(usize, usize, usize)| unsafe { *(from as *const u64) } % 5 != 0;
        let left = spread(&pieces, |part| {
            part.retain(|piece| {
                let read = on_the_card(piece);
                if read {
                    unsafe { *(piece.0 as *mut u64) += *(piece.1 as *const u64) + 1 };
                }
                !read
            });
        });
        assert_eq!(left, pieces.iter().filter(|piece| !on_the_card(piece)).copied().collect::<Pieces>());
        assert!(from.iter().zip(&to).all(|(from, to)| *to == if from % 5 == 0 { 0 } else { from + 1 }));
    }
}
