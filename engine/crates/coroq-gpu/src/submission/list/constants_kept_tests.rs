// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::compute_tests::host_that_says_what_is_wrong;
use super::constant_rows_tests::{Asked, DIRECT, FIRST, STEP, Title, View, wanted, words};
use crate::host::compute_queue::constant_rows;
use crate::host::compute_queue::constants_kept::{LAUNCHES, SWITCH, tests::counted_for_test};
use crate::submission::barriers::stages::DISPATCHED;
use crate::submission::barriers::sync_wait;
use crate::submission::draw::reach::Touch;
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

const STEPS: usize = 17;

impl Asked<'_> {
    fn of(&self, nth: usize, writes: bool) -> Touch {
        Touch::bytes((self.title.memory + FIRST + nth * STEP) as u64, STEP as u64, writes)
    }

    fn told(&mut self, touches: Option<&[Touch]>) {
        self.list.bump_indirect_epoch();
        self.list.list.notes().kept.launch(touches);
    }

    fn runs(&mut self) {
        self.list.list.notes().next_call(DISPATCHED);
        self.list.list.call(|_| {});
    }

    fn reads_and_writes_elsewhere(&mut self, nth: usize) {
        self.copied(nth);
        self.told(Some(&[self.of(nth, false), self.of(nth + 1, true)]));
        self.runs();
        sync_wait(self.list);
    }
}

#[test]
fn launches_read_the_constants_copied_for_the_first_of_them_until_a_launch_writes_there() {
    const NAME: &str = "launches_read_the_constants_copied_for_the_first_of_them_until_a_launch_writes_there";
    if !is_the_child() {
        for (kept, direct, together) in [("0", "1", "0"), ("1", "1", "0"), ("1", "0", "0"), ("1", "1", "1")] {
            let with = [(SWITCH, kept), (DIRECT, direct), (constant_rows::SWITCH, together), ("COROQ_CARD_TIMES", "0")];
            in_a_process_with(module_path!(), NAME, true, &with);
        }
        return;
    }
    host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
    let kept = std::env::var(SWITCH).as_deref() == Ok("1");
    let title = Title::new();
    let played = |what: &str, wanted: Vec<Option<View>>, again: usize, play: &dyn Fn(&mut Asked)| {
        counted_for_test();
        let (read, _) = title.played(what, play);
        let [asked, read_again, ..] = counted_for_test();
        let counted = if kept { [wanted.len(), again] } else { [0; 2] };
        assert_eq!([asked as usize, read_again as usize], counted, "{what}");
        for (n, (read, wanted)) in read.iter().zip(&wanted).enumerate() {
            assert!(wanted.is_none_or(|wanted| *read == wanted), "{what}, launch {n}: {read:x?}");
        }
        assert_eq!(read.len(), wanted.len(), "{what}");
    };
    let of = |nth: usize, turn: u32| Some(wanted(nth, turn));

    played("steps of a sort", vec![of(0, 1); STEPS], STEPS - 1, &|asked| {
        asked.made(0..2, 1);
        (0..STEPS).for_each(|_| asked.reads_and_writes_elsewhere(0));
    });

    let halves = [vec![of(0, 2); 3], vec![of(0, 3); 3]].concat();
    played("written by the launch that read them", halves.clone(), 4, &|asked| {
        asked.made(0..2, 2);
        (0..2).for_each(|_| asked.reads_and_writes_elsewhere(0));
        asked.copied(0);
        asked.told(Some(&[asked.of(0, true)]));
        asked.writes(0..1, 3);
        sync_wait(asked.list);
        (0..3).for_each(|_| asked.reads_and_writes_elsewhere(0));
    });

    played("written by a launch nothing is known of", halves.clone(), 4, &|asked| {
        asked.made(0..2, 2);
        (0..3).for_each(|_| asked.reads_and_writes_elsewhere(0));
        asked.told(None);
        asked.writes(0..1, 3);
        sync_wait(asked.list);
        (0..3).for_each(|_| asked.reads_and_writes_elsewhere(0));
    });

    played("written by a launch nobody told of", halves, 4, &|asked| {
        asked.made(0..2, 2);
        (0..3).for_each(|_| asked.reads_and_writes_elsewhere(0));
        asked.made(0..1, 3);
        (0..3).for_each(|_| asked.reads_and_writes_elsewhere(0));
    });

    played("two in turn", (0..12).map(|n| of(n % 2 * 4, 4)).collect(), 10, &|asked| {
        asked.made(0..8, 4);
        (0..12).for_each(|n| asked.reads_and_writes_elsewhere(n % 2 * 4));
    });

    let rests = usize::from(LAUNCHES);
    played("read again too late", vec![of(0, 5), of(0, 5), of(0, 5)], 1, &|asked| {
        asked.made(0..2, 5);
        for between in [rests - 1, rests, 0] {
            asked.reads_and_writes_elsewhere(0);
            for _ in 0..between {
                asked.told(Some(&[]));
                asked.runs();
            }
        }
    });

    played("copied for a launch the image in the middle leaves out", vec![None, of(0, 6), of(0, 6)], 1, &|asked| {
        asked.made(0..2, 6);
        asked.list.list.leaves_out(words()[1], 1);
        asked.copied(0);
        asked.told(Some(&[asked.of(1, true)]));
        asked.runs();
        asked.list.list.leaves_out_to_here();
        sync_wait(asked.list);
        (0..2).for_each(|_| asked.reads_and_writes_elsewhere(0));
    });

    let its_own = kept.then_some(wanted(0, 7));
    played("read by a launch the image in the middle leaves out", vec![of(0, 7), its_own, of(0, 7)], 2, &|asked| {
        asked.made(0..2, 7);
        asked.reads_and_writes_elsewhere(0);
        asked.list.list.leaves_out(words()[1], 1);
        asked.copied(0);
        asked.told(Some(&[asked.of(1, true)]));
        asked.runs();
        asked.list.list.leaves_out_to_here();
        sync_wait(asked.list);
        asked.reads_and_writes_elsewhere(0);
    });

    played("in a list after it", vec![of(0, 8)], 0, &|asked| {
        asked.made(0..2, 8);
        asked.reads_and_writes_elsewhere(0);
    });
}
