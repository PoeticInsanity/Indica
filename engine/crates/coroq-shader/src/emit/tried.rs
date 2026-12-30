// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

pub const KEEP: &str = "COROQ_MESH_KEEP";
pub const FORKS: &str = "COROQ_MESH_FOLD_FORKS";
pub const FEWER_WAITS: &str = "COROQ_FEWER_WAITS";
pub const PLAIN_PRODUCTS: &str = "COROQ_PLAIN_PRODUCTS";
pub const SLOT_SHIFTS: &str = "COROQ_TABLE_SLOT_SHIFTS";
pub const LISTED_SHIFTS: &str = "COROQ_LISTED_SHIFTS";

pub type Switches = &'static [&'static str];

thread_local! {
    static TRIED: Cell<Switches> = const { Cell::new(&[]) };
}

struct Restore(Switches);

impl Drop for Restore {
    fn drop(&mut self) {
        TRIED.set(self.0);
    }
}

pub fn trying<R>(switches: Switches, f: impl FnOnce() -> R) -> R {
    let _restore = Restore(TRIED.replace(switches));
    f()
}

pub fn tried() -> Switches {
    TRIED.get()
}

pub(crate) fn takes(switch: &str) -> bool {
    tried().contains(&switch)
}

#[cfg(test)]
#[test]
fn a_form_is_tried_only_while_it_is_made() {
    assert!(tried().is_empty() && !takes(KEEP));
    let stopped = std::panic::catch_unwind(|| {
        trying(&[KEEP, FEWER_WAITS], || {
            assert!(takes(KEEP) && takes(FEWER_WAITS) && !takes(FORKS));
            trying(&[SLOT_SHIFTS], || assert!(takes(SLOT_SHIFTS) && !takes(KEEP)));
            assert_eq!(tried(), [KEEP, FEWER_WAITS]);
            panic!("the translation stops short");
        })
    });
    assert!(stopped.is_err() && tried().is_empty());
}
