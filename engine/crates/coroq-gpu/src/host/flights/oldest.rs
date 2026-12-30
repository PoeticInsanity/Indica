// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::fmt::Write;
use std::sync::{Mutex, MutexGuard};

use super::super::clock::now_us;
use super::super::fence_state::LINE_WAIT;
use super::super::removal::dred_on;
use super::{FlightReport, describe_pipelines};
use crate::submission::queue::host_queues;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(in crate::host) enum Seen {
    Standing,
    Landing,
    AtLoss,
}

struct Works {
    seen: Seen,
    at_us: u64,
    text: String,
}

struct Left {
    index: Option<usize>,
    place: Option<String>,
    text: String,
}

#[derive(Default)]
struct Known {
    works: Option<Works>,
    none: bool,
    held: bool,
    left: Option<Left>,
}

static KNOWN: Mutex<Known> = Mutex::new(Known { works: None, none: false, held: false, left: None });

fn known() -> MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

pub(in crate::host) fn keep(seen: Seen, flights: &[FlightReport]) {
    known().keep(seen, now_us(), flights);
}

pub(in crate::host) fn not_read() {
    known().held = true;
    tracing::error!(target: "coroq_gpu::host", "device removal: flights unavailable: {}", held());
}

pub(in crate::host) fn stopped_at(index: Option<usize>, text: String) {
    known().left.get_or_insert(Left { index, place: None, text });
}

pub(in crate::host) fn placed(place: impl Fn(usize) -> Option<String>) {
    if let Some(left) = &mut known().left {
        left.place = left.index.and_then(place);
    }
}

pub(in crate::host) fn told() -> String {
    known().told(now_us(), dred_on())
}

pub(in crate::host) fn may_run_one_of(flights: &[FlightReport], programs: &[&str]) -> bool {
    let oldest_of_its_queue = |&(n, flight): &(usize, &FlightReport)| flights[..n].iter().all(|before| before.queue != flight.queue);
    flights.iter().enumerate().filter(oldest_of_its_queue).any(|(_, flight)| flight.may_run_one_of(programs))
}

fn held() -> String {
    format!("another thread held them for more than {} ms", LINE_WAIT.as_millis())
}

fn programs(flight: &FlightReport) -> usize {
    flight.lists.iter().flat_map(|list| &list.pipelines).flatten().collect::<BTreeSet<_>>().len()
}

fn described(flights: &[FlightReport]) -> Option<String> {
    let (oldest, after) = flights.split_first()?;
    let mut text = format!(
        "submission {} ({} queue, fence {}), {} lists, {} works after it; its programs, list by list as they run:",
        oldest.number, host_queues::name(oldest.queue), oldest.fence, oldest.total, after.len()
    );
    let mut without = 0;
    for list in &oldest.lists {
        if list.pipelines.as_ref().is_some_and(BTreeSet::is_empty) {
            without += 1;
            continue;
        }
        let named = describe_pipelines(list.pipelines.as_ref());
        let _ = write!(text, "\n  list {} ({} of {}): {named}", list.index, list.order + 1, oldest.total);
    }
    let _ = write!(text, "\n  lists with no program: {without}");
    for flight in after {
        let _ = write!(
            text,
            "\n  after it, submission {} ({} queue, fence {}): {} lists, {} programs",
            flight.number, host_queues::name(flight.queue), flight.fence, flight.total, programs(flight)
        );
    }
    Some(text)
}

impl Known {
    fn keep(&mut self, seen: Seen, at_us: u64, flights: &[FlightReport]) {
        match described(flights) {
            Some(text) if self.works.as_ref().is_none_or(|works| works.seen < seen || seen == Seen::Standing && works.seen == seen) => {
                self.works = Some(Works { seen, at_us, text });
            }
            Some(_) => {}
            None => self.none |= seen == Seen::AtLoss,
        }
    }

    fn told(&self, now_us: u64, traced: bool) -> String {
        let mut text = String::new();
        let at_loss = self.works.as_ref().filter(|works| works.seen != Seen::Standing);
        if let Some(works) = at_loss {
            let which = match works.seen {
                Seen::Landing => "the oldest work being landed at the loss, which the card may have ended",
                _ => "the oldest work in flight at the loss",
            };
            let _ = write!(text, "\n{which}: {}", works.text);
        } else if self.none && !self.held {
            text.push_str("\nno work was in flight at the loss");
        } else {
            let why = if self.held { held() } else { "another thread was at the report".to_owned() };
            let _ = write!(text, "\nthe works in flight at the loss were not read: {why}");
            match &self.works {
                Some(works) => {
                    let ms = now_us.saturating_sub(works.at_us) / 1_000;
                    let _ = write!(text, "\nthe oldest {ms} ms before, when the card was found standing: {}", works.text);
                }
                None => text.push_str("; none was noted before"),
            }
        }
        match &self.left {
            Some(Left { place, text: left, .. }) => {
                let place = place.as_ref().map_or_else(String::new, |place| format!("{place}, "));
                let _ = write!(text, "\nthe first list the card had not finished: {place}{left}");
            }
            None if traced => text.push_str("\nthe list the card was at: the breadcrumbs name none"),
            None => text.push_str("\nthe list the card was at: not known without breadcrumbs (COROQ_D3D12_DRED=1 turns them on)"),
        }
        text
    }
}
