// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use super::Player;
use crate::device::fence;
use crate::device::object::This;
use crate::submission::queue::{Releaser, release_held};

const ROUNDS: usize = 16;

#[derive(Clone, Copy)]
pub(super) struct Wait {
    fence: u32,
    value: u64,
    blocks: bool,
}

fn reached(fence: This, value: u64) -> bool {
    for _ in 0..ROUNDS {
        if fence::value(fence) >= value {
            return true;
        }
        crate::host::idle();
        release_held(None, Releaser::Fence);
    }
    fence::value(fence) >= value
}

impl Player {
    pub(super) fn waited_again(&mut self, n: usize) -> bool {
        let Some(fix) = self.program.fixes_of(n).first() else { return false };
        let step = &self.program.steps[n];
        let [_, value, event, ..] = step.words;
        let (thread, wait) = (step.thread, Wait { fence: fix.slot, value, blocks: event == 0 });
        if !self.met(wait) {
            self.owed.insert(thread, wait);
        }
        true
    }

    pub(super) fn owed_before(&mut self, n: usize) {
        if !self.owed.is_empty()
            && let Some(wait) = self.owed.remove(&self.program.steps[n].thread)
            && !self.met(wait)
            && wait.blocks
        {
            self.missed("a wait for the card");
        }
    }

    fn met(&mut self, wait: Wait) -> bool {
        let began = Instant::now();
        let live = self.program.objects.get(wait.fence as usize).map_or(0, |object| object.live);
        let met = live == 0 || reached(live as This, wait.value);
        self.waited += began.elapsed();
        met
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_waited_for_and_given_up_when_nothing_brings_it() {
        let mut made: This = std::ptr::null();
        assert_eq!(fence::create(std::ptr::null(), 3, 0, &fence::FENCE_INTERFACES[0], &mut made), 0);
        assert!(reached(made, 3));
        assert!(!reached(made, 4));
        fence::set(made, 4);
        assert!(reached(made, 4));
        super::super::released(made);
    }
}
