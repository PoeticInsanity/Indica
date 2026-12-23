// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use crate::memory::commit::Room;

const TENTHS: u64 = 6;
const ROOM_MB: u64 = 1024;
const PC_LEAST_MB: u64 = 4 << 10;
const PC_AGAIN_MB: u64 = 6 << 10;
const REFILL_UNDER: u64 = 512 << 20;
pub(super) const REFILL_EVERY: Duration = Duration::from_secs(2);
pub(super) const REFILL_MOST: usize = 256;

static STOPPED: AtomicBool = AtomicBool::new(false);
static LEFT: AtomicU64 = AtomicU64::new(0);
static STAYED: AtomicU64 = AtomicU64::new(0);

fn room_of(value: Option<&str>) -> Option<u64> {
    match value.map(str::trim) {
        Some("0") => None,
        Some(v) => Some(v.parse::<u64>().unwrap_or(ROOM_MB) << 20),
        None => Some(ROOM_MB << 20),
    }
}

fn room() -> Option<u64> {
    static ROOM: OnceLock<Option<u64>> = OnceLock::new();
    *ROOM.get_or_init(|| {
        let room = room_of(std::env::var("COROQ_KEPT_ROOM_MB").ok().as_deref());
        tracing::info!(
            room_mb = room.map(|r| r >> 20),
            "pipelines: those kept from earlier runs stay kept while the card's use is under the copies' cap less this \
             room, or six tenths of the budget if that is higher (COROQ_KEPT_ROOM_MB; 0: six tenths only)"
        );
        room
    })
}

pub(super) fn refills() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_KEPT_REFILL").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            every_s = REFILL_EVERY.as_secs(),
            most = REFILL_MOST,
            under_mb = REFILL_UNDER >> 20,
            "pipelines: those kept from earlier runs and let go at the ceiling are queued again, in their order, once the \
             card's use is back under it (COROQ_KEPT_REFILL=0: made again only at their first draw)"
        );
        on
    })
}

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn stay_past_it() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var("COROQ_KEPT_PAST_CEILING").ok().as_deref());
        tracing::info!(
            on,
            pc_least_mb = PC_LEAST_MB,
            "pipelines: those kept from earlier runs stay made past the card's ceiling too, while the PC's memory has that \
             much left under its commit limit and is not short (COROQ_KEPT_PAST_CEILING=0: released there, as before)"
        );
        on
    })
}

fn pc_holds(room: Room, least_mb: u64) -> bool {
    room != Room::UNKNOWN && room.margin_mb >= least_mb && !room.pressed()
}

pub(super) fn stayed() -> u64 {
    STAYED.load(Relaxed)
}

fn ceiling_of(budget: u64, cap: u64, room: Option<u64>) -> u64 {
    let six = budget / 10 * TENTHS;
    room.map_or(six, |room| six.max(cap.saturating_sub(room)))
}

fn card() -> Option<(u64, u64, u64)> {
    let f = crate::memory::card_budget::figures()?;
    Some((f.budget, f.used, ceiling_of(f.budget, crate::memory::card_budget::copy_cap(f.budget), room())))
}

fn allows(card: Option<(u64, u64, u64)>) -> bool {
    card.is_none_or(|(_, used, ceiling)| used <= ceiling)
}

fn refill_room(card: Option<(u64, u64, u64)>) -> bool {
    card.is_some_and(|(_, used, ceiling)| used.saturating_add(REFILL_UNDER) <= ceiling)
}

pub(super) fn under_for_refill() -> bool {
    refill_room(card()) || (stay_past_it() && pc_holds(crate::memory::commit::room(), PC_AGAIN_MB))
}

pub(super) fn reached() -> bool {
    let card = card();
    if allows(card) {
        return false;
    }
    let (budget, used, ceiling) = card.map_or((0, 0, 0), |(b, u, c)| (b >> 20, u >> 20, c >> 20));
    if stay_past_it() && pc_holds(crate::memory::commit::room(), PC_LEAST_MB) {
        if STAYED.fetch_add(1, Relaxed) == 0 {
            tracing::info!(
                card_used_mb = used,
                card_budget_mb = budget,
                ceiling_mb = ceiling,
                "pipelines: card memory reached the preload ceiling; the pipelines kept from earlier runs stay made all \
                 the same, the PC's memory has room for them (COROQ_KEPT_PAST_CEILING=0: released from then on)"
            );
        }
        return false;
    }
    let left = LEFT.fetch_add(1, Relaxed) + 1;
    if !STOPPED.swap(true, Relaxed) {
        tracing::info!(
            card_used_mb = used,
            card_budget_mb = budget,
            ceiling_mb = ceiling,
            left,
            refill = refills(),
            "pipelines: card memory reached the preload ceiling; the pipelines kept from earlier runs that are made \
             from now on are released, and queued again once the card is back under it (or made again at their \
             first draw)"
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;
    const MIB: u64 = 1 << 20;

    #[test]
    fn preloads_stop_at_six_tenths_of_the_card_budget_without_a_room() {
        let budget = 71 * GIB / 10;
        let ceiling = ceiling_of(budget, budget / 10 * 8, None);
        assert_eq!(ceiling, budget / 10 * TENTHS);
        assert!(allows(Some((budget, 2 * GIB, ceiling))));
        assert!(allows(Some((budget, ceiling, ceiling))));
        assert!(!allows(Some((budget, ceiling + 1, ceiling))));
        assert!(allows(None));
    }

    #[test]
    fn a_large_card_keeps_them_up_to_the_copies_cap_less_the_room() {
        let budget = 14_444 * MIB;
        let cap = budget / 10 * 8;
        let ceiling = ceiling_of(budget, cap, room_of(None));
        assert_eq!(ceiling, cap - 1024 * MIB);
        assert!(allows(Some((budget, 10_418 * MIB, ceiling))));
        assert!(!allows(Some((budget, 11_200 * MIB, ceiling))));
    }

    #[test]
    fn a_small_card_keeps_its_six_tenths() {
        let budget = 7_200 * MIB;
        let cap = budget / 10 * 8 - 768 * MIB;
        assert_eq!(ceiling_of(budget, cap, room_of(None)), budget / 10 * TENTHS);
    }

    #[test]
    fn the_room_is_read_in_megabytes_and_zero_keeps_six_tenths() {
        assert_eq!(room_of(None), Some(1024 * MIB));
        assert_eq!(room_of(Some(" 512 ")), Some(512 * MIB));
        assert_eq!(room_of(Some("x")), Some(1024 * MIB));
        assert_eq!(room_of(Some("0")), None);
    }

    fn pc(margin_mb: u64) -> Room {
        let limit_mb = 40_000;
        Room { margin_mb, available_mb: 6_000, total_mb: 16_384, committed_mb: limit_mb - margin_mb, limit_mb, job_limit_mb: 0 }
    }

    #[test]
    fn they_stay_past_the_ceiling_while_the_pc_has_room_for_them() {
        assert!(pc_holds(pc(15_000), PC_LEAST_MB));
        assert!(pc_holds(pc(PC_LEAST_MB), PC_LEAST_MB));
        assert!(!pc_holds(pc(PC_LEAST_MB - 1), PC_LEAST_MB));
        assert!(!pc_holds(Room { available_mb: 0, ..pc(15_000) }, PC_LEAST_MB));
        assert!(!pc_holds(Room { committed_mb: 39_000, ..pc(15_000) }, PC_LEAST_MB));
        assert!(!pc_holds(Room::UNKNOWN, PC_LEAST_MB));
    }

    #[test]
    fn those_let_go_come_back_only_with_more_room_than_it_took_to_let_them_go() {
        let between = pc((PC_LEAST_MB + PC_AGAIN_MB) / 2);
        assert!(pc_holds(between, PC_LEAST_MB) && !pc_holds(between, PC_AGAIN_MB));
        assert!(pc_holds(pc(PC_AGAIN_MB), PC_AGAIN_MB));
    }

    #[test]
    fn they_stay_unless_the_switch_says_no() {
        assert!(asked(None) && asked(Some("1")));
        assert!(!asked(Some(" 0 ")));
    }

    #[test]
    fn a_refill_waits_for_half_a_gigabyte_under_the_ceiling() {
        let ceiling = 10_531 * MIB;
        assert!(refill_room(Some((0, ceiling - 600 * MIB, ceiling))));
        assert!(!refill_room(Some((0, ceiling - 400 * MIB, ceiling))));
        assert!(!refill_room(None));
    }
}
