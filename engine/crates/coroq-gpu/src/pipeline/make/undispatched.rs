// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use super::{Pending, deferred};

const SWITCH: &str = "COROQ_PIPELINE_UNDISPATCHED_BACK";
const QUICK: Duration = Duration::from_millis(5);

static MAY_GO: AtomicU64 = AtomicU64::new(0);
static TOO_SLOW: AtomicU64 = AtomicU64::new(0);
static AGAIN: AtomicU64 = AtomicU64::new(0);

fn asked_for(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked_for(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            quick_ms = QUICK.as_millis() as u64,
            "pipelines: a compute program no run dispatched is made as the game starts and, when it was quick to make, \
             let go until its first dispatch ({SWITCH}=1; otherwise all are kept)"
        );
        on
    })
}

fn quick(took: Duration) -> bool {
    took < QUICK
}

pub(super) fn may_go(p: &Pending, took: Duration) -> bool {
    if !on() || !deferred::leaves_compute(p) {
        return false;
    }
    let quick = quick(took);
    let n = if quick { &MAY_GO } else { &TOO_SLOW }.fetch_add(1, Relaxed) + 1;
    if quick && (n == 1 || n.is_multiple_of(100)) {
        tracing::info!(
            quick = n,
            kept_as_too_slow = TOO_SLOW.load(Relaxed),
            "pipelines: compute programs no run dispatched, made and let go until their first dispatch"
        );
    }
    quick
}

pub(super) fn made_again(p: &Pending, took: Duration) {
    let n = AGAIN.fetch_add(1, Relaxed) + 1;
    tracing::info!(
        made_again = n,
        us = took.as_micros() as u64,
        key = %p.key,
        "pipelines: a compute program let go as the game started is made again for its first dispatch"
    );
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::{MAKING, NOT_QUEUED};
    use super::*;
    use crate::pipeline::manifest::format::{BuildId, Console, Entry, Manifest, Mark};
    use crate::pipeline::manifest::play::use_in_play;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
    use crate::submission::list::missing_tests::program;

    #[test]
    fn only_what_is_made_again_within_five_ms_is_let_go_and_only_when_asked_for() {
        for (value, on) in [(None, false), (Some("0"), false), (Some(" 1 "), true)] {
            assert_eq!(asked_for(value), on, "{value:?}");
        }
        assert!(quick(Duration::ZERO) && quick(Duration::from_micros(4_999)));
        assert!(!quick(QUICK) && !quick(Duration::from_secs(1)));
    }

    #[test]
    fn a_compute_program_no_run_dispatched_is_let_go_and_made_again_for_its_first_dispatch() {
        if !is_the_child() {
            in_a_process_of_its_own(
                module_path!(),
                "a_compute_program_no_run_dispatched_is_let_go_and_made_again_for_its_first_dispatch",
                true,
            );
            return;
        }
        unsafe {
            std::env::set_var(SWITCH, "1");
            std::env::set_var("COROQ_RAM_EMULATE_MB", "16384");
        }
        crate::host::install_warp();
        assert!(use_in_play(Manifest {
            console: Console::SeriesS,
            build: BuildId::default(),
            shaders: vec![(5, 1)],
            names: Vec::new(),
            layouts: Vec::new(),
            states: Vec::new(),
            records: vec![Entry { flags: 0, shaders: vec![0], state: None }],
            quads: Vec::new(),
            drawn: Vec::new(),
            marks: vec![Mark { record: 0, drawn: Some(0), ..Mark::default() }],
        }));
        let make = |number: u64, asked: u64| {
            let p = Pending::new(vec![program(number)], None);
            p.asked.store(asked, Relaxed);
            p.ahead.store(true, Relaxed);
            p.queue_state.store(MAKING, Relaxed);
            assert!(p.make());
            Arc::new(p)
        };
        assert!(make(1, u64::MAX).available(), "an earlier run dispatched it");
        assert!((2..6).all(|number| make(number, 0).available()), "the menu waited for them, they stay");
        let made: Vec<_> = (6..38).map(|number| make(number, u64::MAX)).collect();
        let gone: Vec<_> = made.iter().filter(|p| !p.finished()).collect();
        println!("{} of {} let go, {} too slow", gone.len(), made.len(), TOO_SLOW.load(Relaxed));
        assert!(!gone.is_empty());
        for (k, p) in gone.into_iter().enumerate() {
            assert!(deferred::leaves(p), "the game creates it once more: it is not made for that");
            assert_eq!(p.queue_state.load(Relaxed), NOT_QUEUED);
            p.asked.store(7, Relaxed);
            p.queue_state.store(MAKING, Relaxed);
            assert!(p.make() && p.available(), "its first dispatch has it");
            assert_eq!(AGAIN.load(Relaxed), k as u64 + 1);
        }
    }
}
