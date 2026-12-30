// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

#[derive(Clone, Copy)]
pub(super) enum Call {
    MapsTargets,
    MapsOthers,
    Scatters,
    TakesAway,
}

const WHAT: [&str; 4] = ["map pages of the render targets' pool", "map pages of other memory", "map scattered pages", "take pages away"];

static CALLS: [[AtomicU64; 4]; WHAT.len()] = [const { [const { AtomicU64::new(0) }; 4] }; WHAT.len()];

pub(super) fn timed<T>(call: Call, pages: usize, work: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let done = work();
    let took = began.elapsed().as_nanos() as u64;
    let [calls, shown, nanos, longest] = &CALLS[call as usize];
    calls.fetch_add(1, Relaxed);
    shown.fetch_add(pages as u64, Relaxed);
    nanos.fetch_add(took, Relaxed);
    longest.fetch_max(took, Relaxed);
    done
}

pub(super) fn line() {
    if let Some(text) = said(CALLS.each_ref().map(|call| call.each_ref().map(|n| n.swap(0, Relaxed)))) {
        let stand = super::PHYSICAL_STATE.try_lock().map(|state| format!("; {} views of its pages stand now", state.views.len()));
        tracing::info!("physical pages: the title's calls since the last line: {text}{}", stand.unwrap_or_default());
    }
}

fn said(calls: [[u64; 4]; WHAT.len()]) -> Option<String> {
    let parts: Vec<String> = calls
        .iter()
        .zip(WHAT)
        .filter(|([calls, ..], _)| *calls != 0)
        .map(|(&[calls, pages, nanos, longest], what)| {
            let ms = |nanos: u64| nanos as f64 / 1e6;
            format!("{calls} {what}, {pages} pages in {:.1} ms, the longest {:.2} ms", ms(nanos), ms(longest))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

#[test]
fn the_line_names_only_the_calls_there_were() {
    assert_eq!(said([[0; 4]; WHAT.len()]), None);
    assert_eq!(
        said([[7_640, 7_640, 133_140_000, 412_000], [0; 4], [0; 4], [3, 900, 2_000_000, 1_104_000]]).unwrap(),
        "7640 map pages of the render targets' pool, 7640 pages in 133.1 ms, the longest 0.41 ms; 3 take pages away, 900 \
         pages in 2.0 ms, the longest 1.10 ms"
    );
}
