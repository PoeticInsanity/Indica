// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12CommandList;
use windows::core::Interface;

use super::calls::is_at;
use super::lock;
use super::still::{self, Left};
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::host::deferred::Deferred;
use crate::presentation::middle_image;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_TOPS_ONCE";

static TURNS: Turns = Turns::of(SWITCH);
static STILL_READ: Mutex<Vec<Option<u64>>> = Mutex::new(Vec::new());
static IMAGES: AtomicU64 = AtomicU64::new(0);
static LISTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let on = middle_image::brings(SWITCH);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: the top levels of the rays {} ({SWITCH}: off unless 1)",
            if on { "are built in the title's image only wherever nothing in it reads them" } else { "are built again in it" }
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::host) struct Read {
    top: Option<u64>,
    unless: Option<u8>,
}

impl Read {
    fn is_left_out(self, left: Left) -> bool {
        self.unless.is_some_and(|with| left.leaves(with))
    }
}

pub(crate) fn keeps_tops() -> bool {
    super::moves() && asked()
}

pub(crate) fn is_read_again(top: u64) -> bool {
    is_among(&lock(&STILL_READ), top)
}

fn is_among(read: &[Option<u64>], top: u64) -> bool {
    read.iter().any(|read| read.is_none_or(|read| read == top))
}

pub(crate) fn note_read(list: &HostList, top: Option<u64>, program: &str) {
    if keeps_tops() {
        list.note_reads_a_top(Read { top, unless: still::runs_again_unless(program) });
    }
}

#[derive(Default)]
pub(super) struct Above {
    lists: Vec<(usize, Vec<u64>)>,
    reads: Vec<Read>,
}

impl Above {
    pub(super) fn note(&mut self, run: &HostList, work: &Deferred) {
        if !work.tops.is_empty() {
            self.lists.push((run.list.direct_list().as_raw() as usize, work.tops.clone()));
        }
        for &read in &work.tops_read {
            if !self.reads.contains(&read) {
                self.reads.push(read);
            }
        }
    }

    pub(super) fn left_out(&self, left: Left) -> Stay {
        if !(keeps_tops() && TURNS.on_in_flight()) {
            return Stay(Vec::new());
        }
        let read = still_read(&self.reads, left);
        let out = |tops: &[u64]| !tops.iter().any(|&top| is_among(&read, top));
        let stay: Vec<usize> = self.lists.iter().filter(|(_, tops)| out(tops)).map(|&(list, _)| list).collect();
        IMAGES.fetch_add(1, Relaxed);
        LISTS[1].fetch_add(stay.len() as u64, Relaxed);
        LISTS[0].fetch_add((self.lists.len() - stay.len()) as u64, Relaxed);
        *lock(&STILL_READ) = read;
        Stay(stay)
    }
}

fn still_read(reads: &[Read], left: Left) -> Vec<Option<u64>> {
    let mut read: Vec<_> = reads.iter().filter(|read| !read.is_left_out(left)).map(|read| read.top).collect();
    read.sort_unstable();
    read.dedup();
    read
}

pub(super) struct Stay(Vec<usize>);

impl Stay {
    pub(super) fn out_of(&self, mut group: Vec<Option<ID3D12CommandList>>) -> Vec<Option<ID3D12CommandList>> {
        if !self.0.is_empty() {
            group.retain(|list| !list.as_ref().is_some_and(|list| self.0.iter().any(|&place| is_at(list, place))));
        }
        group
    }
}

pub(super) fn taken() -> String {
    let images = IMAGES.swap(0, Relaxed);
    let [again, out] = LISTS.each_ref().map(|lists| lists.swap(0, Relaxed));
    if images == 0 {
        return String::new();
    }
    let each = |lists: u64| lists as f64 / images as f64;
    let read = lock(&STILL_READ).len();
    format!(
        "; {:.1} lists of top levels for the rays left out of each, {:.1} built again all the same, {read} top levels read in the last",
        each(out),
        each(again)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIGHT: u8 = 4;
    const FAR: u8 = 7;

    fn read(top: Option<u64>, unless: Option<u8>) -> Read {
        Read { top, unless }
    }

    #[test]
    fn a_top_level_stays_out_only_while_all_that_reads_it_does() {
        let reads = [read(Some(1), Some(LIGHT)), read(Some(1), Some(FAR)), read(Some(2), Some(LIGHT)), read(Some(3), None)];
        let of = |waits: &[u8]| still_read(&reads, Left::for_test(waits));
        assert_eq!(of(&[LIGHT, FAR]), [Some(3)]);
        assert_eq!(of(&[LIGHT]), [Some(1), Some(3)]);
        assert_eq!(of(&[]), [Some(1), Some(2), Some(3)]);
        let picks_any = [read(None, Some(LIGHT)), read(Some(1), Some(LIGHT))];
        assert_eq!(still_read(&picks_any, Left::for_test(&[LIGHT])), []);
        assert_eq!(still_read(&picks_any, Left::for_test(&[FAR])), [None, Some(1)]);
    }
}
