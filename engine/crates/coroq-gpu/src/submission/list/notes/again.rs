// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::counts::{N, add};
use crate::diag::turns::Turns;
use crate::submission::descriptor;
use crate::submission::tablefill::{self, Described};

const ONE_IN: u32 = 61;
const ONE_IN_PLAY: u32 = 997;
const MOST_SAID: u32 = 16;
const WORDS: usize = 16;
pub(super) const SWITCH: &str = "COROQ_NOTES_LOOKED_AGAIN";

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
    phase: u16,
}

fn asked(value: &str, rest_noted: bool, checked: bool) -> u32 {
    match value.trim() {
        "0" => 0,
        "1" => ONE_IN,
        _ if checked => ONE_IN,
        _ if rest_noted => ONE_IN_PLAY,
        _ => 0,
    }
}

fn one_in() -> u32 {
    static ONE: OnceLock<u32> = OnceLock::new();
    *ONE.get_or_init(|| {
        let value = std::env::var(SWITCH).unwrap_or_default();
        let one_in = asked(&value, super::rest().noted(), cfg!(any(test, feature = "diagnostics")));
        tracing::info!(
            on = one_in != 0,
            one_in,
            "command lists noted: {} at the end of its list, and a table that was changed since its call is told ({SWITCH}: 1 one \
             in {ONE_IN}, 0 none; by default one in {ONE_IN_PLAY} where the calls of {} are noted, none elsewhere, one in \
             {ONE_IN} in tests and diagnostic builds)",
            if one_in != 0 {
                "a table or block of constants is now and then looked at again"
            } else {
                "no table or block of constants is looked at again"
            },
            super::REST_SWITCH
        );
        one_in
    })
}

pub(super) fn on() -> bool {
    one_in() != 0
}

pub(super) fn phase_of(seen: Seen) -> u16 {
    if seen == Seen::default() {
        return 0;
    }
    super::number(crate::diag::card_time::guest_phase()).and_then(|phase| phase.try_into().ok()).unwrap_or(0)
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
    static TURNS: Turns = Turns::of(SWITCH);
    let one_in = one_in();
    if one_in == 0 || !TURNS.on() {
        return Seen::default();
    }
    let turn = TURN.get();
    TURN.set((turn + 1) % one_in);
    if turn == 0 && !crate::tape::replaying() { look(at, layout) } else { Seen::default() }
}

pub(super) fn keep(looks: &RefCell<Vec<Look>>, at: u64, layout: u64, seen: Seen, phase: u16) {
    if seen != Seen::default() {
        looks.borrow_mut().push(Look { at, layout, seen, phase });
    }
}

pub(super) fn look_again(looks: &RefCell<Vec<Look>>) {
    static SAID: AtomicU32 = AtomicU32::new(0);
    for Look { at, layout, seen, phase } in looks.borrow_mut().drain(..) {
        add(N::LookedAgain, 1);
        let now = look(at, layout);
        if now.constants != seen.constants {
            add(N::Rewritten, 1);
        }
        if now.views != seen.views {
            add(N::Changed, 1);
            if SAID.fetch_add(1, Relaxed) < MOST_SAID {
                tracing::warn!(
                    phase,
                    at = format_args!("{at:#x}"),
                    layout = format_args!("{layout:#x}"),
                    "command lists noted: a table was changed between its call, in the render phase of this number (0: none \
                     named), and the end of its list ({MOST_SAID} at most are said)"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::counts::{of, text_for_test};
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

    #[test]
    fn a_table_is_looked_at_again_where_it_is_asked_for_in_tests_and_less_often_where_the_rest_is_noted() {
        let each = |rest, checked| ["1", " 1 ", "0", " 0", "", "yes"].map(|value| asked(value, rest, checked));
        assert_eq!(each(false, false), [ONE_IN, ONE_IN, 0, 0, 0, 0]);
        assert_eq!(each(true, false), [ONE_IN, ONE_IN, 0, 0, ONE_IN_PLAY, ONE_IN_PLAY]);
        assert_eq!([each(false, true), each(true, true)], [[ONE_IN, ONE_IN, 0, 0, ONE_IN, ONE_IN]; 2]);
    }

    #[test]
    fn a_table_changed_before_the_end_of_its_list_is_told_with_the_phase_that_bound_it() {
        const NAME: &str = "a_table_changed_before_the_end_of_its_list_is_told_with_the_phase_that_bound_it";
        if !is_the_child() {
            return in_a_process_with(module_path!(), NAME, false, &[(SWITCH, "1")]);
        }
        let mut layout = [0u32; 8];
        layout[2] = 1 | 1 << 24;
        let record: [Cell<u32>; 8] = std::array::from_fn(|_| Cell::new(0));
        let (at, layout, looks) = (record.as_ptr() as u64, layout.as_ptr() as u64, RefCell::default());
        let name = |phase| _ = crate::diag::card_time::name_guest_phase(phase);
        let bound = || {
            (0..ONE_IN).for_each(|_| {
                let seen = one_in_a_few(at, layout);
                keep(&looks, at, layout, seen, phase_of(seen));
            });
        };
        bound();
        look_again(&looks);
        assert_eq!([N::LookedAgain, N::Changed].map(of), [1, 0]);
        [Some("phase 62: made up"), Some("phase 64: made up"), None].into_iter().for_each(|phase| {
            name(phase);
            bound();
        });
        name(Some("phase 11: the last of the list"));
        assert_eq!(looks.borrow().iter().map(|look| look.phase).collect::<Vec<_>>(), [62, 64, 0]);
        record[1].set(7);
        look_again(&looks);
        assert_eq!([N::LookedAgain, N::Changed].map(of), [4, 3]);
    }

    #[test]
    fn a_block_written_before_the_end_of_its_list_is_told_only_where_it_is_looked_at_again() {
        const NAME: &str = "a_block_written_before_the_end_of_its_list_is_told_only_where_it_is_looked_at_again";
        if !is_the_child() {
            return ["0", "1"].iter().for_each(|&asked| in_a_process_with(module_path!(), NAME, false, &[(SWITCH, asked)]));
        }
        let block: [Cell<u32>; WORDS] = std::array::from_fn(|k| Cell::new(k as u32));
        let (at, looks) = (block.as_ptr() as u64, RefCell::default());
        (0..2 * ONE_IN).for_each(|_| keep(&looks, at, BLOCK, one_in_a_few(at, BLOCK), 0));
        block[3].set(7);
        look_again(&looks);
        let (told, text) = ([N::LookedAgain, N::Rewritten, N::Changed].map(of), text_for_test(1.0));
        println!("{text}");
        if on() {
            assert_eq!(told, [2, 2, 0]);
            let said = ["again at the end of their list 2.0: from the start", " in 0, constants written after it in 2 (what"];
            assert!(said.into_iter().all(|said| text.contains(said)));
        } else {
            assert_eq!(told, [0; 3]);
            assert!(text.contains(" not looked at again at the end of their list (COROQ_NOTES_LOOKED_AGAIN=1); "));
            assert!(!text.contains("views changed") && !text.contains("written after"));
        }
    }
}
