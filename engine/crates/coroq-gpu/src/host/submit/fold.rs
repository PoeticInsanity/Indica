// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_STATES, ID3D12GraphicsCommandList, ID3D12GraphicsCommandList7, ID3D12Resource,
};
use windows::core::Interface;

use crate::host::compute_queue::Folded;
use crate::submission::barriers::ORDER_ALL;
use crate::submission::barriers::coalesce::{self, Held};

pub(super) enum Work {
    Sync,
    Folded { at: usize, items: Vec<Folded> },
}

pub(super) struct Next {
    pub(super) barriers: bool,
    pub(super) repeat_sync: bool,
}

pub(super) fn can_fold_here(open: bool, next: impl FnOnce() -> Option<Next>) -> bool {
    open || next().is_some_and(|n| n.barriers || n.repeat_sync)
}

enum Step<'a> {
    Batch(&'a Held),
    Transition(&'a ID3D12Resource, D3D12_RESOURCE_STATES, D3D12_RESOURCE_STATES),
}

fn steps<'a>(work: &'a [Work], full: &'a Held) -> impl Iterator<Item = Step<'a>> {
    work.iter().flat_map(move |w| {
        let items: &'a [Folded] = match w {
            Work::Sync => &[],
            Work::Folded { items, .. } => items,
        };
        let sync = matches!(w, Work::Sync).then_some(Step::Batch(full));
        sync.into_iter().chain(items.iter().map(|item| match item {
            Folded::Batch(batch) => Step::Batch(batch),
            Folded::Transition(resource, before, after) => Step::Transition(resource, *before, *after),
        }))
    })
}

pub(super) fn record(list: &ID3D12GraphicsCommandList, work: &[Work]) -> windows::core::Result<()> {
    let list7: ID3D12GraphicsCommandList7 = list.cast()?;
    let full = Held::new(&[ORDER_ALL], &[]);
    let merging = coalesce::list_on();
    let mut open = Held::default();
    for step in steps(work, &full) {
        match step {
            Step::Batch(batch) => {
                if !merging || !open.absorb(batch) {
                    open.record(&list7);
                    open.clear();
                    let taken = open.absorb(batch);
                    debug_assert!(taken, "an empty batch takes any batch");
                }
            }
            Step::Transition(resource, before, after) => {
                open.record(&list7);
                open.clear();
                unsafe { list.ResourceBarrier(&[crate::host::transition(resource, before, after)]) };
            }
        }
    }
    open.record(&list7);
    Ok(())
}

pub(super) mod tally {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use super::Work;

    const LISTS: usize = 0;
    const WAITS: usize = 1;
    const RECORDED: usize = 2;
    const SENT_AFTER_ALL: usize = 3;
    const LEN: usize = 4;
    const LINE_EVERY: u64 = 5;

    static TOTALS: [AtomicU64; LEN] = [const { AtomicU64::new(0) }; LEN];

    fn count(work: &[Work]) -> (u64, u64) {
        let lists = work.iter().filter(|w| matches!(w, Work::Folded { .. })).count() as u64;
        (lists, work.len() as u64 - lists)
    }

    pub(in crate::host) fn recorded(work: &[Work]) {
        let (lists, waits) = count(work);
        TOTALS[LISTS].fetch_add(lists, Relaxed);
        TOTALS[WAITS].fetch_add(waits, Relaxed);
        TOTALS[RECORDED].fetch_add(1, Relaxed);
    }

    pub(in crate::host) fn sent_after_all(work: &[Work]) {
        TOTALS[SENT_AFTER_ALL].fetch_add(count(work).0, Relaxed);
    }

    pub(in crate::host) fn second(frames: f64) {
        static CALLS: AtomicU64 = AtomicU64::new(0);
        static FRAMES: AtomicU64 = AtomicU64::new(0);
        if !crate::host::compute_queue::folded::on() {
            return;
        }
        FRAMES.fetch_add(frames as u64, Relaxed);
        if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
            return;
        }
        let frames = FRAMES.swap(0, Relaxed).max(1) as f64;
        let t = TOTALS.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames);
        tracing::info!(
            target: "coroq_gpu::host",
            "title lists of barriers only a frame: {:.1} left out, their barriers replayed with {:.1} repeated waits on \
             {:.1} lists of the layer; {:.1} sent after all, no list of the layer to replay them on \
             (COROQ_FOLD_BARRIERS)",
            t[LISTS],
            t[WAITS],
            t[RECORDED],
            t[SENT_AFTER_ALL],
        );
    }
}
