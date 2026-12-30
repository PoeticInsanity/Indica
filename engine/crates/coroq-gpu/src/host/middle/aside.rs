// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use super::ahead::{Added, Ahead, Said};
use super::thread::Relay;
use super::{Why, fail};
use crate::diag::turns::Turns;
use crate::diag::{card_time, frame_chain};

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_TOLD_ASIDE";
const WORTH_A_THREAD: usize = if cfg!(test) { 0 } else { 64 };

static GIVEN: Relay<Given> = Relay::new();
static BACK: Relay<Back> = Relay::new();

const TOLD: usize = 0;
const STOOD: usize = 1;
static SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

struct Given {
    ahead: Ahead,
    number: u64,
    added: Added,
}

pub(super) struct Back {
    number: u64,
    pub(super) ahead: Ahead,
    pub(super) said: Result<Option<Said>, Why>,
}

pub(super) struct Aside(u64);

fn answered(back: &Relay<Back>, number: u64) -> Back {
    loop {
        let back = back.takes();
        if back.number == number {
            return back;
        }
    }
}

impl Aside {
    pub(super) fn over(self) -> Back {
        let (since, chained) = (Instant::now(), frame_chain::mark());
        let back = answered(&BACK, self.0);
        frame_chain::waited_by(chained, frame_chain::key::TURN, frame_chain::Kind::Turn);
        SEEN[STOOD].fetch_add(since.elapsed().as_nanos() as u64, Ordering::Relaxed);
        back
    }
}

pub(super) fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| std::env::var(SWITCH).is_ok_and(|asked| matches!(asked.trim(), "1" | "on" | "true")))
}

fn there() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| {
        let works = || {
            crate::host::frame_thread();
            let _priority = crate::host::landing::priority::enter();
            loop {
                let Given { mut ahead, number, added } = GIVEN.takes();
                let tells = AssertUnwindSafe(|| {
                    let host = crate::host::host().ok_or(Why::Room)?;
                    ahead.tells(host, number, added)
                });
                let Ok(said) = catch_unwind(tells) else {
                    fail(format_args!("what the title's next image is told of the one in the middle could not be worked out ({SWITCH})"))
                };
                BACK.gives(Back { number, ahead, said });
                frame_chain::wakes(frame_chain::key::TURN);
            }
        };
        let started = std::thread::Builder::new().name("coroq-middle-tells".into()).spawn(works);
        if let Err(e) = &started {
            tracing::warn!(target: "coroq_gpu::host", error = %e, "the image in the middle: no thread to tell the next one ({SWITCH})");
        }
        started.is_ok()
    })
}

pub(super) fn wanted(added: Added) -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    TURNS.on() && added.weighs >= WORTH_A_THREAD && !card_time::takes_times() && there()
}

pub(super) fn takes(ahead: Ahead, number: u64, added: Added) -> Aside {
    SEEN[TOLD].fetch_add(1, Ordering::Relaxed);
    GIVEN.gives(Given { ahead, number, added });
    #[cfg(test)]
    if TELLS_AT_ONCE_FOR_TEST.get().is_some() {
        BACK.holds_for_test(|back| back.number == number);
    }
    Aside(number)
}

#[cfg(test)]
pub(crate) static TELLS_AT_ONCE_FOR_TEST: OnceLock<()> = OnceLock::new();

pub(super) fn taken(images: u64) -> String {
    match SEEN.each_ref().map(|count| count.swap(0, Ordering::Relaxed)) {
        [0, _] => String::new(),
        [told, stood] => {
            let each = |sum: f64| sum / images.max(1) as f64;
            format!(
                "; {:.1} times an image the next one told aside by a thread of our own, its lists stood {:.3} ms behind it ({SWITCH})",
                each(told as f64),
                each(stood as f64 / 1e6)
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_submission_takes_its_own_answer_and_drops_one_nobody_came_for() {
        let relay = Relay::new();
        let gives = |number| relay.gives(Back { number, ahead: Ahead::default(), said: Ok(None) });
        gives(4);
        std::thread::scope(|s| {
            let own = s.spawn(|| answered(&relay, 5).number);
            std::thread::sleep(std::time::Duration::from_millis(20));
            assert!(!own.is_finished(), "the answer to another submission is not its own");
            gives(5);
            assert_eq!(own.join().unwrap(), 5);
        });
    }
}
