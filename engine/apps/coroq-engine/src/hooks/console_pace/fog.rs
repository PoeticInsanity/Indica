// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering::Acquire, Ordering::Release};

use coroq_hle::fog_rests::{self, Fog};

use super::beat::{Step, Why};

static PLACED: AtomicBool = AtomicBool::new(false);

pub(super) const UNASKED: bool = true;

pub(super) unsafe fn place(_: usize) -> Result<(), String> {
    fog_rests::asks();
    PLACED.store(true, Release);
    Ok(())
}

pub(super) fn placed() -> bool {
    PLACED.load(Acquire)
}

pub(super) fn may_rest() -> bool {
    cfg!(test) || fog_rests::may_rest()
}

pub(super) fn goes(step: Step, rests_next: bool) {
    fog_rests::choose(as_told(step, rests_next));
}

fn as_told(step: Step, rests_next: bool) -> Fog {
    match step {
        Step::Rest => Fog::Rests,
        Step::Run(Why::Off) => Fog::Off,
        Step::Run(_) if rests_next => Fog::Keeps,
        Step::Run(_) => Fog::Runs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rests_unless_told_otherwise() {
        let rests = |value: Option<&str>| super::super::asked(value).0 >> super::super::FOG & 1;
        assert_eq!([None, Some("0"), Some("fog"), Some("probes")].map(rests), [1, 0, 1, 0]);
    }

    #[test]
    fn it_is_kept_before_it_rests_and_not_followed_while_the_switch_is_off() {
        assert_eq!([true, false].map(|next| as_told(Step::Rest, next)), [Fog::Rests; 2]);
        for why in [Why::Due, Why::Calm, Why::Wanted, Why::Slow, Why::Late] {
            assert_eq!([true, false].map(|next| as_told(Step::Run(why), next)), [Fog::Keeps, Fog::Runs], "{why:?}");
        }
        assert_eq!([true, false].map(|next| as_told(Step::Run(Why::Off), next)), [Fog::Off; 2]);
    }
}
