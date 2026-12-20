// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::Figures;

const SMALL_CARD: u64 = 10 << 30;
const EVERY: Duration = Duration::from_secs(1);
const STEP: u64 = 32 << 20;
const SAID: u64 = 256 << 20;
const TRIES: u32 = 5;

fn on(host: &crate::host::Host) -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    if let Some(&on) = ON.get() {
        return on;
    }
    let memory = card_memory_of(crate::memory::ballast::effective_size(), super::requested());
    let set = std::env::var("COROQ_VRAM_RESERVE").ok();
    let uma = host.uma();
    let on = reserve_for(set.as_deref(), uma, memory);
    *ON.get_or_init(|| {
        tracing::info!(
            on,
            card_mb = memory >> 20,
            integrated = ?uma,
            "card memory: the card's memory reserved for this process on cards under {} MB of their own or of the \
             asked budget (COROQ_VRAM_RESERVE={})",
            SMALL_CARD >> 20,
            set.as_deref().map_or("unset", str::trim)
        );
        on
    })
}

fn reserve_for(asked: Option<&str>, uma: Option<bool>, memory: u64) -> bool {
    let asked = asked.map(|v| v.trim().to_ascii_lowercase());
    match asked.as_deref() {
        _ if uma == Some(true) => false,
        Some("0" | "off" | "false" | "no") => false,
        Some("1" | "on" | "true" | "yes") => true,
        _ => uma == Some(false) && memory != 0 && memory < SMALL_CARD,
    }
}

fn card_memory_of(adapter: u64, named: u64) -> u64 {
    if named != 0 && (adapter == 0 || named < adapter) { named } else { adapter }
}

fn target(available: u64, current: u64, budget: u64) -> u64 {
    available.max(current).min(budget)
}

fn due(target: u64, set: Option<u64>, current: u64) -> bool {
    target != 0 && set.is_none_or(|s| s.abs_diff(target) >= STEP || current.saturating_add(STEP) < target)
}

fn line(target: u64, now: u64, available: u64, budget: u64, system: u64, before: u64) -> String {
    format!(
        "card memory: {} MB of the card's own reserved for this process (COROQ_VRAM_RESERVE): asked {} MB, the \
         system could reserve {} MB, budget {} MB (the system's {} MB), held before {} MB",
        now >> 20,
        target >> 20,
        available >> 20,
        budget >> 20,
        system >> 20,
        before >> 20
    )
}

struct Reservation {
    at: Option<Instant>,
    set: Option<u64>,
    refused: u32,
}

static RESERVATION: Mutex<Reservation> = Mutex::new(Reservation { at: None, set: None, refused: 0 });

pub(super) fn look(figures: Option<Figures>) {
    let Some(f) = figures else { return };
    let Some(host) = crate::host::made() else { return };
    if !on(host) {
        return;
    }
    let mut r = match RESERVATION.try_lock() {
        Ok(r) => r,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return,
    };
    if r.refused >= TRIES || r.at.is_some_and(|at| at.elapsed() < EVERY) {
        return;
    }
    r.at = Some(Instant::now());
    let Some([[_, _, available, current], _]) = host.video_memory_groups() else { return };
    let target = target(available, current, f.budget);
    if !due(target, r.set, current) {
        return;
    }
    match host.reserve_video_memory(target) {
        Ok(()) => {
            let now = host.video_memory_groups().map_or(target, |[own, _]| own[3]);
            let said = line(target, now, available, f.budget, f.system, current);
            if r.set.is_none_or(|s| s.abs_diff(target) >= SAID) {
                tracing::info!("{said}");
            } else {
                tracing::debug!("{said}");
            }
            (r.set, r.refused) = (Some(target), 0);
        }
        Err(e) => {
            r.refused += 1;
            if r.refused == 1 || r.refused == TRIES {
                tracing::warn!(
                    "card memory: the system refused to reserve {} MB of the card's own ({e}; it could reserve {} MB, \
                     {} MB held){}",
                    target >> 20,
                    available >> 20,
                    current >> 20,
                    if r.refused == TRIES { "; not asked again" } else { "" }
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;

    #[test]
    fn small_discrete_cards_reserve_by_default_and_larger_ones_do_not() {
        for memory in [4 * GB, 6 * GB, 8176 * MB, 8 * GB, 10_067 * MB, card_memory_of(16 * GB, 7178 * MB)] {
            assert!(reserve_for(None, Some(false), memory));
            assert!(reserve_for(Some(" "), Some(false), memory));
        }
        for memory in [10 * GB, 12 * GB, 16 * GB, 24 * GB, card_memory_of(16 * GB, 20 * GB)] {
            assert!(!reserve_for(None, Some(false), memory));
        }
        assert!(!reserve_for(None, Some(false), 0));
        assert!(!reserve_for(None, None, 8 * GB));
    }

    #[test]
    fn the_switch_turns_it_off_and_on_but_never_on_an_integrated_card() {
        assert!(!reserve_for(Some("0"), Some(false), 8 * GB));
        assert!(reserve_for(Some("1"), Some(false), 16 * GB));
        assert!(reserve_for(Some("1"), None, 16 * GB));
        assert!(!reserve_for(None, Some(true), 512 * MB));
        assert!(!reserve_for(Some("1"), Some(true), 512 * MB));
        assert!(reserve_for(Some("auto"), Some(false), 8 * GB));
        assert!(!reserve_for(Some("auto"), Some(false), 16 * GB));
    }

    #[test]
    fn the_reservation_is_the_budget_at_most_what_the_system_can_reserve() {
        assert_eq!(target(7300 * MB, 0, 7300 * MB), 7300 * MB);
        assert_eq!(target(3900 * MB, 0, 7300 * MB), 3900 * MB);
        assert_eq!(target(15_000 * MB, 0, 7178 * MB), 7178 * MB);
        assert_eq!(target(100 * MB, 3900 * MB, 7300 * MB), 3900 * MB);
        assert_eq!(target(0, 0, 7300 * MB), 0);
    }

    #[test]
    fn the_reservation_is_set_again_on_a_change_of_32_mb_or_when_the_system_holds_less() {
        assert!(due(7178 * MB, None, 0));
        assert!(!due(0, None, 0));
        assert!(!due(7200 * MB, Some(7178 * MB), 7178 * MB));
        assert!(due(7210 * MB, Some(7178 * MB), 7178 * MB));
        assert!(due(7178 * MB, Some(7178 * MB), 7146 * MB - 1));
        assert!(!due(7178 * MB, Some(7178 * MB), 7146 * MB));
    }
}
