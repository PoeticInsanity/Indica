// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::counts::{N, add};
use crate::submission::descriptor;
use crate::submission::tablefill::{self, Described};

const ONE_IN: u32 = 61;
const MOST_SAID: u32 = 16;
const WORDS: usize = 16;

pub(super) const BLOCK: u64 = u64::MAX;

thread_local! {
    static TURN: Cell<u32> = const { Cell::new(0) };
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Seen {
    views: u64,
    constants: u64,
}

pub(super) struct Look {
    at: u64,
    layout: u64,
    seen: Seen,
}

fn mixed(words: impl Iterator<Item = u32>) -> u64 {
    words.fold(1, |sum: u64, word| (sum.rotate_left(23) ^ u64::from(word)).wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1
}

fn block(at: u64) -> [u32; WORDS] {
    let mut bytes = [0u8; 4 * WORDS];
    crate::host::read_title(at as *const u8, &mut bytes);
    std::array::from_fn(|k| u32::from_ne_bytes(bytes.as_chunks().0[k]))
}

fn look(at: u64, layout: u64) -> Seen {
    if layout == BLOCK {
        return Seen { views: 1, constants: mixed(block(at).into_iter()) };
    }
    let described = if layout == 0 { tablefill::unfilled(at) } else { Described::Transient(layout) };
    let mut named = Vec::new();
    tablefill::entries(described, &mut named);
    let records: Vec<[u32; 8]> = named.iter().map(|k| descriptor::read_record(at + 32 * u64::from(k & tablefill::INDEX))).collect();
    let blocks = records.iter().filter_map(descriptor::constants_in).filter(|(at, size)| *at != 0 && *size >= 4 * WORDS as u32);
    Seen { views: mixed(records.iter().copied().flatten()), constants: mixed(blocks.flat_map(|(at, _)| block(at))) }
}

pub(super) fn one_in_a_few(at: u64, layout: u64) -> Seen {
    let turn = TURN.get();
    TURN.set((turn + 1) % ONE_IN);
    if turn == 0 && !crate::tape::replaying() { look(at, layout) } else { Seen::default() }
}

pub(super) fn keep(looks: &RefCell<Vec<Look>>, at: u64, layout: u64, seen: Seen) {
    if seen != Seen::default() {
        looks.borrow_mut().push(Look { at, layout, seen });
    }
}

pub(super) fn look_again(looks: &RefCell<Vec<Look>>) {
    static SAID: AtomicU32 = AtomicU32::new(0);
    for Look { at, layout, seen } in looks.borrow_mut().drain(..) {
        add(N::LookedAgain, 1);
        let now = look(at, layout);
        if now.constants != seen.constants {
            add(N::Rewritten, 1);
        }
        if now.views != seen.views {
            add(N::Changed, 1);
            if SAID.fetch_add(1, Relaxed) < MOST_SAID {
                tracing::warn!(
                    at = format_args!("{at:#x}"),
                    layout = format_args!("{layout:#x}"),
                    "command lists noted: a table was changed between its call and the end of its list ({MOST_SAID} at most \
                     are said)"
                );
            }
        }
    }
}
