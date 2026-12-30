// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::device::object::This;
use crate::submission::indirect::whole;

use super::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Why {
    OnPurpose = 0,
    NoPipeline,
    OtherKind,
    Numbers,
    Indices,
    Rectangles,
    Reads,
}

const REASONS: usize = 7;

const SAID: u64 = 16;

static LEFT_OUT: [AtomicU64; REASONS] = [const { AtomicU64::new(0) }; REASONS];

thread_local! {
    static BECAUSE: Cell<Why> = const { Cell::new(Why::Reads) };
}

impl Why {
    const FAULTS: [Why; REASONS - 1] =
        [Why::NoPipeline, Why::OtherKind, Why::Numbers, Why::Indices, Why::Rectangles, Why::Reads];

    pub(crate) fn text(self) -> &'static str {
        match self {
            Why::OnPurpose => "a program left out on purpose",
            Why::NoPipeline => "no pipeline made for it",
            Why::OtherKind => "a pipeline of another kind",
            Why::Numbers => "its numbers could not be read or bounded",
            Why::Indices => "its index buffer has no copy the card can read",
            Why::Rectangles => "its rectangles could not be made into triangles",
            Why::Reads => "what it reads could not be bound",
        }
    }
}

pub(super) fn because(why: Why) -> bool {
    BECAUSE.set(why);
    false
}

pub(crate) fn note(why: Why) {
    LEFT_OUT[why as usize].fetch_add(1, Relaxed);
}

pub(crate) fn since_the_last_line() -> String {
    text(&LEFT_OUT.each_ref().map(|n| n.swap(0, Relaxed)))
}

fn text(left: &[u64; REASONS]) -> String {
    let of = |why: Why| left[why as usize];
    let faults: u64 = Why::FAULTS.into_iter().map(of).sum();
    let mut text = match faults {
        0 => "none".to_owned(),
        _ => {
            let each: Vec<String> =
                Why::FAULTS.into_iter().filter(|&why| of(why) > 0).map(|why| format!("{}: {}", of(why), why.text())).collect();
            format!("{faults} ({})", each.join(", "))
        }
    };
    if of(Why::OnPurpose) > 0 {
        text.push_str(&format!(", and {} of programs left out on purpose", of(Why::OnPurpose)));
    }
    text
}

impl State {
    pub(crate) fn count_dropped(&self) -> Why {
        let because = BECAUSE.replace(Why::Reads);
        let why = if self.left_out_on_purpose() { Why::OnPurpose } else { because };
        note(why);
        let pipeline = self.pipeline as This;
        let computes = || crate::pipeline::host_pipeline(pipeline).is_some_and(|p| p.compute);
        if !crate::pipeline::is_builder(pipeline) && (crate::pipeline::is_skipped(pipeline) || computes()) {
            whole::left_out();
        }
        why
    }

    pub(super) fn note_dropped(&self, what: &'static str) {
        static TOLD: AtomicU64 = AtomicU64::new(0);
        let why = self.count_dropped();
        if why != Why::OnPurpose && TOLD.load(Relaxed) < SAID && TOLD.fetch_add(1, Relaxed) < SAID {
            tracing::warn!(
                program = crate::pipeline::program_hashes(self.pipeline as This).next(),
                frame = crate::submission::frame::current(),
                "a {what} left out of its picture: {} (the first {SAID} are said; the line of the frame rate counts them all)",
                why.text()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_says_how_many_and_why() {
        assert_eq!(text(&[0; REASONS]), "none");
        assert_eq!(text(&[7, 0, 0, 0, 0, 0, 0]), "none, and 7 of programs left out on purpose");
        assert_eq!(
            text(&[2, 0, 0, 1, 3, 0, 0]),
            "4 (1: its numbers could not be read or bounded, 3: its index buffer has no copy the card can read), and 2 of \
             programs left out on purpose"
        );
        assert_eq!(text(&[0, 5, 0, 0, 0, 0, 0]), "5 (5: no pipeline made for it)");
        for (at, why) in Why::FAULTS.into_iter().enumerate() {
            assert_eq!(why as usize, at + 1, "a place of its own in the counts");
        }
    }

    #[test]
    fn a_reason_goes_with_the_draw_it_was_told_for() {
        let state = State::default();
        assert!(!because(Why::Indices));
        assert_eq!([state.count_dropped(), state.count_dropped()], [Why::Indices, Why::Reads]);
        because(Why::Numbers);
        because(Why::NoPipeline);
        assert_eq!(state.count_dropped(), Why::NoPipeline, "the last one told");
    }
}
