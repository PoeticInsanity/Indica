// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;

use windows_sys::Win32::System::Threading::{GetCurrentProcessorNumber, GetCurrentThread, SetThreadAffinityMask};

use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_LAYER_THREADS_ON";

thread_local! {
    static LEFT: Cell<usize> = const { Cell::new(0) };
}

fn apart_of(asked: &str, other: usize, every: usize) -> usize {
    match asked.trim() {
        "other" => other,
        "any" if other != 0 => every,
        mask => mask.strip_prefix("0x").and_then(|digits| usize::from_str_radix(digits, 16).ok()).unwrap_or(0),
    }
}

fn move_to(mask: usize) -> usize {
    unsafe { SetThreadAffinityMask(GetCurrentThread(), mask) }
}

pub fn asked_for(asked: &str) -> usize {
    apart_of(asked, super::offload() as usize, super::affinity().map_or(0, |(process, _)| process))
}

pub fn settle_on(apart: usize) -> bool {
    match (apart != 0, LEFT.get()) {
        (true, 0) => {
            let left = move_to(apart);
            LEFT.set(left);
            left != 0
        }
        (false, left) if left != 0 => {
            LEFT.set(0);
            move_to(left) != 0
        }
        _ => false,
    }
}

fn apart() -> usize {
    static APART: OnceLock<usize> = OnceLock::new();
    *APART.get_or_init(|| {
        let asked = std::env::var(SWITCH).unwrap_or_default();
        let apart = asked_for(&asked);
        tracing::info!(
            %asked,
            processors = format_args!("{apart:#x}"),
            "thread placement: the layer's threads that record for the card, send, land, look through the heap and decode \
             the sound {} ({SWITCH}: other, the processors of the other L3 domain where there are two; any, those of both; \
             0x..., these processors)",
            if apart == 0 { "run where they did" } else { "run apart from the title's" }
        );
        apart
    })
}

pub fn settle() {
    static TURNS: Turns = Turns::of(SWITCH);
    let apart = apart();
    settle_on(if apart != 0 && TURNS.on() { apart } else { 0 });
}

pub(crate) fn beside_the_title() -> bool {
    let here = unsafe { GetCurrentProcessorNumber() };
    here >= 64 || super::offload() >> here & 1 == 0
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};

    use super::{apart_of, move_to, settle_on};

    #[test]
    fn the_processors_are_read_from_the_switch() {
        let of = |other: usize, asked: [&str; 4]| asked.map(|asked| apart_of(asked, other, 0xFFFF));
        assert_eq!(of(0xFF00, ["", "frame", "0", "0xzz"]), [0; 4]);
        assert_eq!(of(0xFF00, ["other", "any", " 0xf0 ", "any "]), [0xFF00, 0xFFFF, 0xF0, 0xFFFF]);
        assert_eq!(of(0, ["other", "any", "0x3", ""]), [0, 0, 3, 0]);
    }

    #[test]
    fn a_thread_goes_apart_and_comes_back_where_it_was() {
        std::thread::spawn(|| {
            let (mut whole, mut pc) = (0, 0);
            assert_ne!(unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut whole, &mut pc) }, 0);
            let apart = 1 << whole.trailing_zeros();
            let now = || {
                let mask = move_to(whole);
                move_to(mask);
                mask
            };
            for (asked, moves) in [(0, false), (apart, true), (apart, false), (0, true), (0, false), (apart, true), (0, true)] {
                assert_eq!(settle_on(asked), moves);
                assert_eq!(now(), if asked == 0 { whole } else { asked });
            }
        })
        .join()
        .unwrap();
    }
}
