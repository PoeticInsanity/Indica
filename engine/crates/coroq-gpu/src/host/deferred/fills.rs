// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use super::{PREPARING, Step};
use crate::diag::turns::Turns;
use crate::memory::fed_heap::frame_pages;
use crate::memory::{regions, safe_copy, watch};
use crate::textures::views::title_pages;

const SWITCH: &str = "COROQ_FILLS_TOGETHER";

const AHEAD: usize = 4;
const LINE: usize = 64;
const LINES: usize = 16;

static TURNS: Turns = Turns::of(SWITCH);

static DONE: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
const TIMES: usize = 0;
const HELD: usize = 1;
const IN_THE_CARD: usize = 2;
const ALONE: usize = 3;
const NANOSECONDS: usize = 4;

type Fill = (usize, usize, usize);

thread_local! {
    static KEPT: Cell<Vec<Fill>> = const { Cell::new(Vec::new()) };
}

fn asked(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1" | "on" | "true"))
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref()) && !cfg!(feature = "diagnostics");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the fills of upload memory from the title's are done {} ({SWITCH}: off by default, 1 on)",
            if on { "together for the lists sent at once, the next ones asked of memory meanwhile" } else { "one after the other" }
        );
        on
    }) && TURNS.on()
}

#[derive(Default)]
struct Place {
    from: usize,
    to: usize,
    whole: bool,
    _standing: Option<watch::Reading>,
}

impl Place {
    fn around(at: usize, len: usize) -> Option<Place> {
        let ((from, to), standing) = match regions::committed_heap_holding(at, len) {
            Some(heap) => (heap, None),
            None => {
                let (from, to) = title_pages::view_holding(at, len)?;
                let standing = watch::title_memory_reading_now(from, to - from)?;
                if title_pages::view_holding(at, len) != Some((from, to)) {
                    return None;
                }
                ((from, to), Some(standing))
            }
        };
        Some(Place { from, to, whole: !regions::touches_taken(from, to - from), _standing: standing })
    }

    fn holds(&self, at: usize, len: usize) -> bool {
        self.from <= at && at.saturating_add(len) <= self.to
    }
}

#[derive(Default)]
struct Places([Place; 2]);

impl Places {
    fn read_in_place(&mut self, at: usize, len: usize) -> bool {
        let Places([last, before]) = self;
        if !last.holds(at, len) {
            std::mem::swap(last, before);
            if !last.holds(at, len) {
                let Some(found) = Place::around(at, len) else { return false };
                *last = found;
            }
        }
        last.whole || !regions::touches_taken(at, len)
    }
}

fn ask(fill: Option<&Fill>) {
    let Some(&(_, src, len)) = fill else { return };
    for line in (src & !(LINE - 1)..src.saturating_add(len)).step_by(LINE).take(LINES) {
        unsafe { std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(line as *const i8) };
    }
}

fn read_in_the_card(fills: &mut Vec<Fill>) -> u64 {
    let held = fills.len();
    if fills.iter().any(|&(_, src, len)| frame_pages::on_card(src, len).is_some())
        && let Some(mut card) = frame_pages::read_together()
    {
        card.read_all(fills);
    }
    (held - fills.len()) as u64
}

fn copied_in_place(fills: &mut Vec<Fill>) {
    let mut places = Places::default();
    fills.iter().take(AHEAD).for_each(|fill| ask(Some(fill)));
    let mut left = 0;
    for at in 0..fills.len() {
        ask(fills.get(at + AHEAD));
        let (dst, src, len) = fills[at];
        if len == 0 || places.read_in_place(src, len) && safe_copy::copy_known(src as *const u8, dst as *mut u8, len) {
            continue;
        }
        fills[left] = fills[at];
        left += 1;
    }
    fills.truncate(left);
}

pub(super) struct Fills(Vec<Fill>);

impl Fills {
    pub(super) fn of_a_submission() -> Fills {
        Fills(KEPT.take())
    }

    pub(super) fn hold(&mut self, step: &Step) -> bool {
        match *step {
            Step::Fill(dst, src, len, _) => {
                self.0.push((dst, src, len));
                return true;
            }
            Step::Refresh(..) | Step::Exact(..) | Step::GpuWrite(..) => {}
            Step::Copy(..) | Step::Run(_) | Step::Host(_) | Step::HostRead(..) => self.run(),
        }
        false
    }

    pub(super) fn run(&mut self) {
        if self.0.is_empty() {
            return;
        }
        let _zone = coroq_telemetry::zone!("step: fills of upload memory together");
        let started = Instant::now();
        let held = self.0.len() as u64;
        let in_the_card = read_in_the_card(&mut self.0);
        copied_in_place(&mut self.0);
        let alone = self.0.len() as u64;
        for (dst, src, len) in self.0.drain(..) {
            let _read = safe_copy::step();
            crate::host::copy_mapped(dst as *mut u8, src as *const u8, len, false);
        }
        crate::host::fill_ways(crate::host::FILL_ON_CPU, held);
        let took = started.elapsed();
        let counts =
            [(TIMES, 1), (HELD, held), (IN_THE_CARD, in_the_card), (ALONE, alone), (NANOSECONDS, took.as_nanos() as u64)];
        for (count, n) in counts {
            DONE[count].fetch_add(n, Relaxed);
        }
        PREPARING[0].fetch_add(took.as_nanos() as u64, Relaxed);
    }
}

impl Drop for Fills {
    fn drop(&mut self) {
        self.0.clear();
        KEPT.set(std::mem::take(&mut self.0));
    }
}

pub(in crate::host) fn line() -> String {
    let [times, held, in_the_card, alone, ns] = DONE.each_ref().map(|count| count.swap(0, Relaxed));
    if times == 0 {
        return String::new();
    }
    format!(
        "; {held} of them held and done together in {times} times, {in_the_card} of these read in the card's memory, many at a \
         time, and {alone} one by one, their bytes not standing still, {:.0} ns each ({SWITCH})",
        ns as f64 / held.max(1) as f64
    )
}

#[cfg(test)]
pub(crate) fn done_together_for_test(fills: &[Fill]) -> [u64; 2] {
    let of = || [IN_THE_CARD, ALONE].map(|count| DONE[count].load(Relaxed));
    let before = of();
    Fills(fills.to_vec()).run();
    let after = of();
    [after[0] - before[0], after[1] - before[1]]
}

#[cfg(test)]
mod tests;
