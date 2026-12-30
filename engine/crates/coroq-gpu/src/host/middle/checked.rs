// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use super::super::flights::{Late, line};
use super::super::{Host, HostList, fence_state, finished};
use super::Why;
use crate::submission::allocators::Memory;
use crate::submission::queue::host_queues::GRAPHICS;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_CHECKED";

static LOOKS: AtomicU64 = AtomicU64::new(0);
static NS: AtomicU64 = AtomicU64::new(0);
static MOST_NS: AtomicU64 = AtomicU64::new(0);
static FAULTS: AtomicU64 = AtomicU64::new(0);
static SHOWN_AGAIN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MEANWHILE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|value| value.trim() != "0")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: before its lists go to the card again, {} ({SWITCH}: on unless 0)",
            if on { "looks whether all they read is still held for them" } else { "nothing is looked at" }
        );
        on
    })
}

pub(crate) fn slot_shows_again(showed: bool, shows: bool) {
    if showed && super::asked() {
        SHOWN_AGAIN[usize::from(!shows)].fetch_add(1, Relaxed);
    }
}

fn shown_again() -> [u64; 2] {
    SHOWN_AGAIN.each_ref().map(|count| count.load(Relaxed))
}

#[derive(Default)]
pub(super) struct Reads {
    submissions: Vec<u64>,
    memory: Vec<Memory>,
    slots: [u64; 2],
}

impl Reads {
    pub(super) fn begun() -> Reads {
        Reads { slots: shown_again(), ..Reads::default() }
    }

    pub(super) fn sends(&mut self, number: u64, runs: &[&HostList]) {
        if on() {
            self.submissions.push(number);
            runs.iter().for_each(|run| self.memory.extend(run.recorded_in()));
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Faults {
    card_lost: bool,
    landed: usize,
    out_of_line: usize,
    unfinished: usize,
    lists_taken_back: usize,
}

struct Sent {
    number: u64,
    queue: usize,
    fence: u64,
}

fn in_line(submissions: &[u64], landed: u64, flights: &[Sent], done: Option<u64>) -> Faults {
    let mut faults = Faults::default();
    for &number in submissions {
        match flights.iter().find(|flight| flight.number == number) {
            _ if number <= landed => faults.landed += 1,
            None => faults.out_of_line += 1,
            Some(flight) => {
                let unfinished = flight.queue != GRAPHICS || done.is_some_and(|done| flight.fence > done);
                faults.unfinished += usize::from(unfinished);
            }
        }
    }
    faults
}

fn faults(host: &Host, reads: &Reads, all_drawn: bool) -> Faults {
    let done = host.completed(&host.fences[GRAPHICS]);
    let Some(done) = done.filter(|_| !fence_state::lost() && fence_state::removed_reason(&host.device).is_none()) else {
        return Faults { card_lost: true, ..Faults::default() };
    };
    let flights: Vec<Sent> = line()
        .line
        .iter()
        .filter_map(|item| match item {
            Late::Run(flight) => Some(Sent { number: flight.number, queue: flight.queue, fence: flight.fence }),
            _ => None,
        })
        .collect();
    let lists_taken_back = reads.memory.iter().filter(|memory| !memory.is_as_recorded()).count();
    Faults { lists_taken_back, ..in_line(&reads.submissions, finished(), &flights, all_drawn.then_some(done)) }
}

pub(super) fn all(host: &Host, reads: &Reads, all_drawn: bool) -> Result<(), Why> {
    if !on() {
        return Ok(());
    }
    let began = Instant::now();
    let found = faults(host, reads, all_drawn);
    let took = began.elapsed().as_nanos() as u64;
    LOOKS.fetch_add(1, Relaxed);
    NS.fetch_add(took, Relaxed);
    MOST_NS.fetch_max(took, Relaxed);
    for ((count, now), before) in MEANWHILE.iter().zip(shown_again()).zip(reads.slots) {
        count.fetch_add(now.saturating_sub(before), Relaxed);
    }
    if found == Faults::default() {
        return Ok(());
    }
    let count = FAULTS.fetch_add(1, Relaxed) + 1;
    if count.is_power_of_two() {
        tracing::warn!(
            target: "coroq_gpu::host",
            count,
            submissions = ?reads.submissions,
            lists = reads.memory.len(),
            "the image in the middle: not sent, what its lists read may be gone: {found:?} ({SWITCH})"
        );
    }
    Err(Why::Gone)
}

pub(super) fn taken() -> String {
    let [looks, ns, most] = [&LOOKS, &NS, &MOST_NS].map(|count| count.swap(0, Relaxed));
    let [other, none] = MEANWHILE.each_ref().map(|count| count.swap(0, Relaxed));
    format!(
        "{looks} looked at before they went to the card, in {:.1} us each and {:.1} us at the most, {other} view slots of the \
         title's showing something else since its image began and {none} nothing any more",
        ns as f64 / 1e3 / looks.max(1) as f64,
        most as f64 / 1e3
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_image_reads_is_looked_at_unless_told_not_to() {
        assert!([None, Some(""), Some("1")].into_iter().all(asked));
        assert!(!asked(Some(" 0 ")));
    }

    #[test]
    fn an_image_goes_again_only_while_all_of_it_is_in_line_and_drawn() {
        let sent = |number, fence| Sent { number, queue: GRAPHICS, fence };
        let line = [sent(4, 40), sent(5, 50), sent(6, 60)];
        let none = Faults::default();
        assert_eq!(in_line(&[4, 5], 3, &line, Some(50)), none);
        assert_eq!(in_line(&[4, 5], 4, &line, Some(50)), Faults { landed: 1, ..none });
        assert_eq!(in_line(&[5, 6], 4, &line, Some(50)), Faults { unfinished: 1, ..none });
        assert_eq!(in_line(&[5, 7, 8], 4, &line, Some(90)), Faults { out_of_line: 2, ..none });
        assert_eq!(in_line(&[5, 6], 4, &line, None), none, "each part waits for the title's own");
        let elsewhere = [Sent { number: 5, queue: GRAPHICS + 1, fence: 1 }];
        assert_eq!([Some(50), None].map(|done| in_line(&[5], 4, &elsewhere, done)), [Faults { unfinished: 1, ..none }; 2]);
    }
}
