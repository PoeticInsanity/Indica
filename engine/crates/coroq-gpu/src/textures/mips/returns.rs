// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = requested(std::env::var("COROQ_MIP_KEEP_RETURNS").ok().as_deref());
        tracing::info!(
            on,
            "kept mip textures: one the title asked for again while it was kept gets a second \
             chance before it is dropped for room (COROQ_MIP_KEEP_RETURNS, =0 off)"
        );
        on
    })
}

fn requested(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub(super) fn spare_oldest<K>(
    kept: &mut BTreeMap<u64, K>,
    tick: &mut u64,
    mut take: impl FnMut(&K, u64) -> bool,
) -> usize {
    let most = kept.len();
    let mut moved = 0;
    while moved < most {
        let Some((&since, entry)) = kept.first_key_value() else {
            break;
        };
        let next = *tick + 1;
        if !take(entry, next) {
            break;
        }
        let Some(entry) = kept.remove(&since) else {
            break;
        };
        *tick = next;
        kept.insert(next, entry);
        moved += 1;
    }
    if moved > 0 {
        COUNTS[SPARED].fetch_add(moved as u64, Relaxed);
    }
    moved
}

const FOUND: usize = 0;
const NOT_FOUND: usize = 1;
const SPARED: usize = 2;
const RETURNED_DROPPED: usize = 3;
static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(super) fn found() {
    COUNTS[FOUND].fetch_add(1, Relaxed);
}

pub(super) fn not_found() {
    COUNTS[NOT_FOUND].fetch_add(1, Relaxed);
}

pub(super) fn returned_dropped() {
    COUNTS[RETURNED_DROPPED].fetch_add(1, Relaxed);
}

pub(super) fn changes() -> [u64; 2] {
    [FOUND, NOT_FOUND].map(|k| COUNTS[k].load(Relaxed))
}

const AGES_S: [u64; 9] = [1, 2, 3, 4, 5, 6, 8, 10, 20];
pub(super) const AGES: usize = AGES_S.len() + 1;
static RETURNED: [[AtomicU64; AGES]; 2] = [const { [const { AtomicU64::new(0) }; AGES] }; 2];

fn age_class(age: Duration) -> usize {
    AGES_S.iter().position(|&s| age < Duration::from_secs(s)).unwrap_or(AGES_S.len())
}

pub(super) fn returned_after(age: Duration, bytes: u64) {
    let class = age_class(age);
    for (count, more) in RETURNED.iter().zip([1, bytes]) {
        count[class].fetch_add(more, Relaxed);
    }
}

pub(super) fn by_age(kept: impl Iterator<Item = (Duration, u64)>) -> [u64; AGES] {
    kept.fold([0; AGES], |mut bytes, (age, more)| {
        bytes[age_class(age)] += more;
        bytes
    })
}

pub(super) fn report() {
    static SAID: Mutex<Option<(Instant, [u64; 4])>> = Mutex::new(None);
    let now: [u64; 4] = std::array::from_fn(|i| COUNTS[i].load(Relaxed));
    if now == [0; 4] {
        return;
    }
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said
            .as_ref()
            .is_some_and(|(at, last)| *last == now || at.elapsed() < Duration::from_secs(30))
        {
            return;
        }
        *said = Some((Instant::now(), now));
    }
    let [found, not_found, spared, dropped] = now;
    tracing::info!(
        "kept mip textures since the start: {found} changes answered from a kept texture \
         (returns), {not_found} read (not kept), {spared} second chances given, {dropped} \
         textures asked for again dropped all the same (COROQ_MIP_KEEP_RETURNS {})",
        if enabled() { "on" } else { "off" }
    );
    let [times, bytes] = RETURNED.each_ref().map(|counts| counts.each_ref().map(|n| n.load(Relaxed)));
    let mb = |bytes: [u64; AGES]| bytes.map(|n| n >> 20);
    tracing::info!(
        "kept mip textures by the time since the title let them go, under {AGES_S:?} s, then longer: asked for again since \
         the start {times:?} times, {:?} MB; kept now {:?} MB",
        mb(bytes),
        mb(super::kept_by_age()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kept_texture_counts_once_by_its_age() {
        let ages = [0, 999, 1_000, 3_999, 9_999, 10_000, 19_999, 20_000, 3_600_000].map(Duration::from_millis);
        assert_eq!(ages.map(age_class), [0, 0, 1, 3, 7, 8, 8, 9, 9]);
        let kept = by_age(ages.iter().zip(1..).map(|(&age, bytes)| (age, bytes)));
        assert_eq!(kept, [3, 3, 0, 4, 0, 0, 0, 5, 13, 17]);
    }

    #[test]
    fn a_texture_asked_for_again_is_counted_with_its_bytes() {
        returned_after(Duration::from_millis(4_500), 64 << 10);
        let [times, bytes] = RETURNED.each_ref().map(|counts| counts[4].load(Relaxed));
        assert!(times >= 1 && bytes >= 64 << 10);
    }
}
