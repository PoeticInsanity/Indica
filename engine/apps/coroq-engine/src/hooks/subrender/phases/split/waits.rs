// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{Part, base, left, sites, switches, sync};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum For {
    Writes,
    Exit,
    End(Part),
    Cut { by: usize, name: Option<usize> },
    Table(usize),
    Lock(usize),
    Earlier,
}

fn is_lighting(part: Part) -> bool {
    !matches!(part, Part::P11A | Part::P11B)
}

fn part_says(part: Part) -> &'static str {
    match part {
        Part::LightA => "A1",
        Part::LightA2 => "A2",
        Part::LightB => "B",
        Part::LightC => "C",
        Part::P11A => "11 A",
        Part::P11B => "11 B",
    }
}

fn cut_says(part: Part, by: usize) -> &'static str {
    let parts = if is_lighting(part) { [Part::LightA, Part::LightA2, Part::LightB] } else { [Part::P11A; 3] };
    parts.get(by).map_or("an earlier part", |&p| part_says(p))
}

#[derive(Clone, Copy, Debug)]
struct Cause {
    part: Part,
    after: usize,
    on: For,
    us: u64,
    longest: u64,
    times: u32,
}

impl Cause {
    fn says(&self, frames: f64) -> String {
        let on = match self.on {
            For::Writes => "the buffers A2 writes".to_owned(),
            For::Exit => "A1 to leave".to_owned(),
            For::End(part) => format!("the end of {}", part_says(part)),
            For::Cut { by, name: Some(name) } => format!("{} of {}", left::name_says(name), cut_says(self.part, by)),
            For::Cut { by, name: None } => format!("all that {} binds", cut_says(self.part, by)),
            For::Table(block) => format!("an earlier part to fill table {block:#x}"),
            For::Lock(block) => format!("another thread to fill table {block:#x}"),
            For::Earlier => "the phases queued before it".to_owned(),
        };
        let place = if self.after == 0 { String::new() } else { format!(" before title+{:#x}", self.after) };
        format!(
            "{}{place} for {on} {:.2} ({}, {:.2})",
            part_says(self.part),
            self.us as f64 / 1000.0 / frames,
            self.times,
            self.longest as f64 / 1000.0
        )
    }
}

struct Causes(Vec<Cause>);

impl Causes {
    const KEPT_MOST: usize = 256;
    const SAID_MOST: usize = 14;

    const fn new() -> Self {
        Self(Vec::new())
    }

    fn add(&mut self, part: Part, after: usize, on: For, us: u64) {
        let same = |c: &&mut Cause| (c.part, c.after, c.on) == (part, after, on);
        if let Some(cause) = self.0.iter_mut().find(same) {
            cause.us += us;
            cause.longest = cause.longest.max(us);
            cause.times += 1;
        } else if self.0.len() < Self::KEPT_MOST {
            self.0.push(Cause { part, after, on, us, longest: us, times: 1 });
        }
    }

    fn take(&mut self, frames: f64) -> Option<String> {
        let mut causes = std::mem::take(&mut self.0);
        causes.sort_by_key(|c| std::cmp::Reverse(c.us));
        let (told, rest) = causes.split_at(causes.len().min(Self::SAID_MOST));
        let mut text = told.iter().map(|c| c.says(frames)).collect::<Vec<_>>().join("; ");
        if !rest.is_empty() {
            let ms = rest.iter().map(|c| c.us).sum::<u64>() as f64 / 1000.0 / frames;
            text.push_str(&format!("; {} others {ms:.2}", rest.len()));
        }
        (!text.is_empty()).then_some(text)
    }
}

static CAUSES: [Mutex<Causes>; 2] = [const { Mutex::new(Causes::new()) }; 2];

fn causes(part: Part) -> MutexGuard<'static, Causes> {
    CAUSES[usize::from(!is_lighting(part))].lock().unwrap_or_else(PoisonError::into_inner)
}

static FIRST_US: AtomicU64 = AtomicU64::new(0);
static LATER_US: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static SPAN_US: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static HERE: Cell<Option<(Part, usize)>> = const { Cell::new(None) };
    static LOCK_ASKED_US: Cell<u64> = const { Cell::new(0) };
}

pub(super) fn queued() {
    FIRST_US.store(0, Ordering::Release);
}

pub(super) fn began(part: Part, now: u64) {
    HERE.set(Some((part, 0)));
    if let Some(later) = LATER_US.get(part as usize) {
        let first = FIRST_US.compare_exchange(0, now, Ordering::AcqRel, Ordering::Acquire);
        later.fetch_add(now.saturating_sub(first.err().unwrap_or(now)), Ordering::Relaxed);
    }
}

pub(super) fn body(body: usize) {
    if let Some((part, _)) = HERE.get() {
        HERE.set(Some((part, body)));
    }
}

pub(super) fn ended() {
    HERE.set(None);
}

pub(super) fn first() -> u64 {
    FIRST_US.load(Ordering::Acquire)
}

pub(super) fn all_ended(first: u64, now: u64) {
    SPAN_US.fetch_add(now.saturating_sub(first), Ordering::Relaxed);
}

fn call_after(body: usize) -> usize {
    if body == 0 {
        return 0;
    }
    let after = unsafe { ((body - 8) as *const usize).read_volatile() }.wrapping_sub(base());
    let bodies = [sites::LIGHTING_BODY..sites::LIGHTING_BODY_END, sites::P11_BODY..sites::P11_BODY_END];
    if bodies.iter().any(|b| b.contains(&after)) { after } else { 0 }
}

pub(super) fn note(on: For, us: u64) {
    if us != 0
        && let Some((part, body)) = HERE.get()
    {
        causes(part).add(part, call_after(body), on, us);
    }
}

pub(super) fn lock_asked() {
    if switches().profile {
        LOCK_ASKED_US.set(sync::now_us().max(1));
    }
}

pub(in crate::hooks) fn table_locked(block: usize) {
    let asked = LOCK_ASKED_US.replace(0);
    if asked != 0 {
        note(For::Lock(block), sync::now_us().saturating_sub(asked));
    }
}

pub(super) fn span_says(frames: f64) -> String {
    let ms = |c: &AtomicU64| c.swap(0, Ordering::Relaxed) as f64 / 1000.0 / frames;
    let [a1, a2, b, c] = LATER_US.each_ref().map(ms);
    format!(
        "{:.2} ms from the first part's start to the last one's end (A starts {a1:.2} ms after the first, A2 {a2:.2}, \
         B {b:.2}, C {c:.2})",
        ms(&SPAN_US)
    )
}

pub(super) fn tell(part: Part, frames: f64) {
    let what = if is_lighting(part) { "lighting" } else { "phase 11" };
    let said = causes(part).take(frames);
    if let Some(said) = said {
        tracing::info!(
            "{what} waits over {frames:.0} frames (COROQ_LIGHTING_PROF), ms a frame (times, the longest): {said}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_told_by_its_part_its_place_and_what_it_waits_for() {
        let mut causes = Causes::new();
        let view = For::Cut { by: 1, name: Some(0x24E) };
        for us in [1_000, 3_000] {
            causes.add(Part::LightB, 0x015B_5C75, view, us);
        }
        causes.add(Part::LightB, 0x015B_5C70, view, 500);
        causes.add(Part::LightC, 0, For::Exit, 9_000);
        causes.add(Part::LightA2, 0x015B_578C, For::Cut { by: 0, name: None }, 2_500);
        causes.add(Part::LightA2, 0x015B_5728, For::Lock(0x2B), 40);
        assert_eq!(
            causes.take(2.0).unwrap(),
            "C for A1 to leave 4.50 (1, 9.00); \
             B before title+0x15b5c75 for view 0x24e of A2 2.00 (2, 3.00); \
             A2 before title+0x15b578c for all that A1 binds 1.25 (1, 2.50); \
             B before title+0x15b5c70 for view 0x24e of A2 0.25 (1, 0.50); \
             A2 before title+0x15b5728 for another thread to fill table 0x2b 0.02 (1, 0.04)"
        );
        assert_eq!(causes.take(2.0), None, "each line starts anew");
    }

    #[test]
    fn the_longest_waits_are_told_and_the_others_counted() {
        let mut causes = Causes::new();
        for block in 0..2 * Causes::KEPT_MOST {
            causes.add(Part::P11B, 0, For::Table(block), 10_000 - block as u64);
        }
        let said = causes.take(1.0).unwrap();
        assert!(said.starts_with("11 B for an earlier part to fill table 0x0 10.00 (1, 10.00); "), "{said}");
        assert_eq!(said.matches("; ").count(), Causes::SAID_MOST, "{said}");
        assert!(said.contains(&format!("; {} others ", Causes::KEPT_MOST - Causes::SAID_MOST)), "{said}");
    }

    #[test]
    fn a_wait_is_placed_by_the_call_the_body_made_last() {
        let after = |rva: usize| {
            let stack = [base().wrapping_add(rva), 0];
            call_after(std::hint::black_box(&stack).as_ptr() as usize + 8)
        };
        for inside in [sites::LIGHTING_B_START, sites::P11_B_START] {
            assert_eq!(after(inside), inside);
        }
        assert_eq!([after(sites::LIGHTING_BODY - 1), after(0x1234), call_after(0)], [0; 3], "no call of the body");
    }

    #[test]
    fn the_length_of_the_whole_set_counts_from_its_first_part() {
        queued();
        for (part, now) in [(Part::LightA2, 1_000), (Part::LightA, 1_500), (Part::P11A, 1_700), (Part::LightC, 3_000)] {
            began(part, now);
        }
        assert_eq!(first(), 1_000);
        all_ended(first(), 13_000);
        ended();
        assert_eq!(
            span_says(1.0),
            "12.00 ms from the first part's start to the last one's end (A starts 0.50 ms after the first, A2 0.00, \
             B 0.00, C 2.00)"
        );
        assert!(span_says(1.0).starts_with("0.00 ms"), "each line starts anew");
    }
}
