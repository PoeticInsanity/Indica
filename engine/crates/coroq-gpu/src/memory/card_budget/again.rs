// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock, PoisonError};

use super::{Figures, pressure};
use crate::memory::host_pools::{Living, tell_again};

const CALM_FOR_MS: u64 = 3_000;
const APART_MS: u64 = 15_000;
const ROOM: u64 = 384 << 20;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_RESIDENCY_AGAIN").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            on,
            calm_for_ms = CALM_FOR_MS,
            apart_ms = APART_MS,
            room_mb = ROOM >> 20,
            "residency priorities: {} (COROQ_RESIDENCY_AGAIN)",
            if on {
                "told again once the card, full a moment before, has had room for that long, so that the system brings \
                 back what it had moved to the PC's memory"
            } else {
                "told once, when a block is made or its use changes"
            }
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Second {
    Full,
    Near,
    Calm,
}

fn second_of(used: u64, budget: u64, level: u8, over: bool, commit_near: bool) -> Second {
    if over || level >= pressure::GIVE || used > budget {
        Second::Full
    } else if level == pressure::CALM && !commit_near && used.saturating_add(ROOM) <= budget {
        Second::Calm
    } else {
        Second::Near
    }
}

struct Watch {
    full: bool,
    calm_since: Option<u64>,
    last: Option<u64>,
}

impl Watch {
    const NEW: Self = Self { full: false, calm_since: None, last: None };

    fn due(&mut self, now: u64, second: Second) -> bool {
        self.full |= second == Second::Full;
        if !self.full || second != Second::Calm {
            self.calm_since = None;
            return false;
        }
        let since = *self.calm_since.get_or_insert(now);
        if now - since < CALM_FOR_MS || self.last.is_some_and(|last| now - last < APART_MS) {
            return false;
        }
        *self = Self { last: Some(now), ..Self::NEW };
        true
    }
}

fn living() -> Living {
    let mut all = Living::default();
    crate::textures::heap::living(&mut all);
    crate::textures::resource::living(&mut all);
    crate::memory::shadow::living(&mut all);
    crate::memory::heaps::living(&mut all);
    crate::memory::alias_pool::living(&mut all);
    crate::presentation::upscale::ngx_memory::living(&mut all);
    all
}

pub(crate) fn second() {
    static WATCH: Mutex<Watch> = Mutex::new(Watch::NEW);
    if !crate::memory::hybrid::residency_priority() || !on() {
        return;
    }
    let Some(Figures { used, budget, .. }) = super::figures() else { return };
    let second = second_of(used, budget, pressure::level(), pressure::over(), pressure::commit_near());
    if !WATCH.lock().unwrap_or_else(PoisonError::into_inner).due(crate::host::now_ms(), second) {
        return;
    }
    let started = std::time::Instant::now();
    let told = tell_again(living());
    tracing::info!(
        above_normal = told.above,
        normal = told.normal,
        mb = told.bytes >> 20,
        changed_meanwhile = told.changed,
        refused = told.refused,
        ms = started.elapsed().as_millis() as u64,
        used_mb = used >> 20,
        budget_mb = budget >> 20,
        moved_out_mb = crate::memory::resident::moved_out() >> 20,
        "residency priorities: told again, the card was full and has had room for {} s (COROQ_RESIDENCY_AGAIN)",
        CALM_FOR_MS / 1000
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn times(seconds: impl IntoIterator<Item = Second>) -> Vec<u64> {
        let mut watch = Watch::NEW;
        (0u64..).zip(seconds).filter(|&(n, second)| watch.due(n * 1000, second)).map(|(n, _)| n).collect()
    }

    fn of(text: &str) -> Vec<Second> {
        text.chars()
            .map(|c| match c {
                'F' => Second::Full,
                'n' => Second::Near,
                _ => Second::Calm,
            })
            .collect()
    }

    #[test]
    fn a_card_that_was_never_full_is_left_alone() {
        assert!(times(of(&"-".repeat(60))).is_empty());
        assert!(times(of(&"n--------".repeat(8))).is_empty());
    }

    #[test]
    fn it_waits_for_three_seconds_of_calm_and_tells_once() {
        assert_eq!(times(of(&format!("FF{}", "-".repeat(60)))), [5]);
        assert_eq!(times(of("F--n--F---n----")), [14]);
        assert!(times(of("F--n--n--n--F--")).is_empty());
    }

    #[test]
    fn two_times_are_fifteen_seconds_apart_and_none_is_lost() {
        assert_eq!(times(of(&format!("F----F{}", "-".repeat(30)))), [4, 19]);
        assert_eq!(times(of(&format!("F----{}F{}", "-".repeat(20), "-".repeat(30)))), [4, 29]);
    }

    #[test]
    fn a_card_is_full_past_its_budget_and_calm_with_room_only() {
        let calm = |used, budget| second_of(used, budget, pressure::CALM, false, false);
        assert_eq!(calm(13 * GB, 12 * GB), Second::Full);
        assert_eq!(calm(12 * GB, 12 * GB), Second::Near);
        assert_eq!(calm(12 * GB - ROOM + 1, 12 * GB), Second::Near);
        assert_eq!(calm(12 * GB - ROOM, 12 * GB), Second::Calm);
        assert_eq!(second_of(6 * GB, 12 * GB, pressure::GIVE, false, false), Second::Full);
        assert_eq!(second_of(6 * GB, 12 * GB, pressure::LOWER, false, false), Second::Near);
        assert_eq!(second_of(6 * GB, 12 * GB, pressure::CALM, true, false), Second::Full);
        assert_eq!(second_of(6 * GB, 12 * GB, pressure::CALM, false, true), Second::Near);
    }
}
