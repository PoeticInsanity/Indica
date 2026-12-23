// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use super::card_budget::physical;

mod kernel;

const OUT_LEAST: u64 = 128 << 20;
const LOST_AFTER: u32 = 3;

static FIRST: AtomicI64 = AtomicI64::new(i64::MIN);

static MOVED: AtomicU64 = AtomicU64::new(0);

struct Others {
    bytes: AtomicU64,
    unread: AtomicU32,
}

impl Others {
    const fn new() -> Self {
        Self { bytes: AtomicU64::new(u64::MAX), unread: AtomicU32::new(0) }
    }

    fn told(&self, read: Option<&kernel::Figures>) {
        if let Some(k) = read {
            self.bytes.store(k.every_card.saturating_sub(k.ours_card), Relaxed);
            self.unread.store(0, Relaxed);
        } else if self.unread.fetch_add(1, Relaxed) + 1 >= LOST_AFTER {
            self.bytes.store(u64::MAX, Relaxed);
        }
    }

    fn known(&self) -> Option<u64> {
        Some(self.bytes.load(Relaxed)).filter(|&bytes| bytes != u64::MAX)
    }

    fn lost(&self) -> bool {
        self.unread.load(Relaxed) >= LOST_AFTER
    }
}

static OTHERS: Others = Others::new();

pub(crate) fn moved_out() -> u64 {
    MOVED.load(Relaxed)
}

pub(crate) fn others() -> Option<u64> {
    OTHERS.known()
}

pub(crate) fn others_lost() -> bool {
    OTHERS.lost()
}

pub(crate) fn missing_now() -> Option<u64> {
    let [_, ours, ..] = crate::host::host()?.video_memory()?;
    Some(kernel::moved(ours, &kernel::read_if_open()?))
}

pub(crate) fn line() {
    let Some(host) = crate::host::host() else { return };
    let Some([own, shared]) = host.video_memory_groups() else { return };
    let mb = |b: i64| b / (1 << 20);
    let (budget, ours, pc) = (own[0] as i64, own[1] as i64, shared[1] as i64);
    let card = crate::memory::ballast::card_memory();
    let start = Instant::now();
    let by_kernel = if card.is_some() || physical::by_counters() { kernel::read() } else { None };
    let took = start.elapsed().as_secs_f64() * 1e3;
    if physical::by_counters() {
        OTHERS.told(by_kernel.as_ref());
    }
    let Some((total, used)) = card else {
        let missing = by_kernel.map_or(0, |k| kernel::moved(ours.max(0) as u64, &k));
        MOVED.store(missing, Relaxed);
        tracing::info!(
            "card memory: this process {} MB on the card by the system's count (budget {} MB), {} MB of the PC's for the \
             card{}{}{}",
            mb(ours),
            mb(budget),
            mb(pc),
            if by_kernel.is_some() { kernel_text(by_kernel, ours) } else { "; what lies on the card not known (no NVML)".to_owned() },
            if missing >= OUT_LEAST { ": MOVED OUT, frames may be slow" } else { "" },
            read_text(by_kernel, took)
        );
        return;
    };
    let (total, used) = (total as i64, used as i64);
    let others = used - ours;
    let first = match FIRST.compare_exchange(i64::MIN, others, Relaxed, Relaxed) {
        Ok(_) => others,
        Err(first) => first,
    };
    let guessed = (first - others).max(0);
    let missing = by_kernel.map_or(guessed, |k| kernel::moved(ours.max(0) as u64, &k) as i64);
    MOVED.store(missing as u64, Relaxed);
    tracing::info!(
        "card memory: on the card by NVML {} of {} MB for every program; this process {} MB by the system's count \
         (budget {} MB), {} MB of the PC's for the card; NVML's less the process's {} MB, {} MB at the first line: about \
         {} MB of this process counted on the card and not there (if the other programs hold what they held){}{}{}{}",
        mb(used),
        mb(total),
        mb(ours),
        mb(budget),
        mb(pc),
        mb(others),
        mb(first),
        mb(guessed),
        kernel_text(by_kernel, ours),
        if missing as u64 >= OUT_LEAST { ": MOVED OUT, frames may be slow" } else { "" },
        ngx(),
        read_text(by_kernel, took)
    );
}

fn read_text(by_kernel: Option<kernel::Figures>, took_ms: f64) -> String {
    by_kernel.map_or(String::new(), |_| format!("; the system's counters read in {took_ms:.1} ms"))
}

fn kernel_text(by_kernel: Option<kernel::Figures>, ours: i64) -> String {
    let Some(k) = by_kernel else { return String::new() };
    let mb = |b: u64| b >> 20;
    format!(
        "; by the system's counters by process: this process {} MB on the card and {} MB in the PC's memory for it, \
         every program {} MB on the card (the others {} MB): {} MB of this process counted on the card and not there",
        mb(k.ours_card),
        mb(k.ours_pc),
        mb(k.every_card),
        mb(k.every_card.saturating_sub(k.ours_card)),
        mb(kernel::moved(ours.max(0) as u64, &k))
    )
}

fn ngx() -> String {
    if !crate::presentation::upscale::ngx_memory::on() {
        return String::new();
    }
    let [made, bytes, high, refused] = crate::presentation::upscale::ngx_memory::counts();
    let [alive, alive_bytes] = crate::presentation::upscale::ngx_memory::live();
    format!(
        "; NGX's resources made by the layer {made} ({} MB), {high} of them on the card at the high residency priority, \
         {refused} refused; held by NGX now {alive} ({} MB)",
        bytes >> 20,
        alive_bytes >> 20
    )
}

#[test]
fn counters_that_stop_answering_are_forgotten_until_they_answer_again() {
    let read = kernel::Figures { ours_card: 3000 << 20, ours_pc: 0, every_card: 4500 << 20 };
    let others = Others::new();
    others.told(None);
    others.told(None);
    assert_eq!((others.known(), others.lost()), (None, false), "not read yet");
    others.told(Some(&read));
    assert_eq!((others.known(), others.lost()), (Some(1500 << 20), false));
    others.told(None);
    others.told(None);
    assert_eq!((others.known(), others.lost()), (Some(1500 << 20), false), "two reads missed: the last figure holds");
    others.told(None);
    assert_eq!((others.known(), others.lost()), (None, true));
    others.told(None);
    assert_eq!((others.known(), others.lost()), (None, true));
    others.told(Some(&read));
    assert_eq!((others.known(), others.lost()), (Some(1500 << 20), false));
}
