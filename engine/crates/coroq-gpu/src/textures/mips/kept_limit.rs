use super::{Store, recent};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = cap_on(std::env::var("COROQ_MIP_KEPT_CAP").ok().as_deref());
        tracing::info!(
            on,
            "mip store: the kept mip textures held to a twenty-fourth of the card's target, 128 to 512 MB; on a card \
             whose target is over 12 GB in a PC of 30 GB or more with room in memory and commit, up to a tenth of the \
             target, at most 2 GB (COROQ_MIP_KEPT_HIGH: on unless 0); one let go less than {} s ago stays while \
             the use is under the budget (COROQ_MIP_KEPT_CAP: on unless 0)",
            recent::time().as_secs()
        );
        on
    })
}

fn cap_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn zero_budget_is_none() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = cap_on(std::env::var("COROQ_MIP_KEPT_ZERO_BUDGET").ok().as_deref());
        tracing::info!(
            on,
            "mip store: a card budget the system reports as zero {} (COROQ_MIP_KEPT_ZERO_BUDGET: on unless 0)",
            if on { "counts as no budget: nothing is kept" } else { "is taken as a budget" }
        );
        on
    })
}

fn high_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| cap_on(std::env::var("COROQ_MIP_KEPT_HIGH").ok().as_deref()))
}

pub(super) const KEPT_LEAST: u64 = 128 << 20;
pub(super) const KEPT_MOST: u64 = 512 << 20;

const MIN_RAM: u64 = 30 << 30;
const SMALL_TARGET: u64 = 12 << 30;
const MAX_CEILING: u64 = 2048 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Headroom {
    pub(super) total_ram: u64,
    pub(super) avail_ram: u64,
    pub(super) commit: Option<u64>,
}

fn allows_high(headroom: Option<Headroom>, was_high: bool) -> bool {
    const ENTER_AVAIL: u64 = 8 << 30;
    const STAY_AVAIL: u64 = 6 << 30;
    const ENTER_COMMIT: u64 = 512 << 20;
    const STAY_COMMIT: u64 = 256 << 20;
    let (avail, commit) = if was_high { (STAY_AVAIL, STAY_COMMIT) } else { (ENTER_AVAIL, ENTER_COMMIT) };
    headroom.is_some_and(|m| m.total_ram >= MIN_RAM && m.avail_ram >= avail && m.commit.is_some_and(|c| c >= commit))
}

pub(super) fn allowance(target: Option<u64>, headroom: Option<Headroom>, was_high: bool) -> (u64, bool) {
    let Some(target) = target else { return (0, false) };
    if target <= SMALL_TARGET || !high_on() || !allows_high(headroom, was_high) {
        return ((target / 24).clamp(KEPT_LEAST, KEPT_MOST), false);
    }
    let ramp = KEPT_MOST + (target - SMALL_TARGET) / 3;
    (ramp.min(target / 10).min(MAX_CEILING), true)
}

static TOTAL: AtomicU64 = AtomicU64::new(0);
static ROOM: AtomicU64 = AtomicU64::new(0);
static BELOW_MIN_RAM: AtomicBool = AtomicBool::new(false);
static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static HIGH: AtomicBool = AtomicBool::new(false);

const MB: u64 = 1 << 20;

fn publish(h: Option<Headroom>) {
    match h {
        None => TOTAL.store(0, Relaxed),
        Some(h) => {
            let commit = h.commit.map_or(u64::from(u32::MAX), |c| (c / MB).min(u64::from(u32::MAX - 1)));
            ROOM.store((h.avail_ram / MB).min(u64::from(u32::MAX)) << 32 | commit, Relaxed);
            TOTAL.store(h.total_ram / MB, Relaxed);
        }
    }
}

pub(super) fn reading() -> Option<Headroom> {
    let total = TOTAL.load(Relaxed);
    if total == 0 {
        return None;
    }
    let room = ROOM.load(Relaxed);
    let commit = room & 0xFFFF_FFFF;
    Some(Headroom {
        total_ram: total * MB,
        avail_ram: (room >> 32) * MB,
        commit: (commit != u64::from(u32::MAX)).then_some(commit * MB),
    })
}

pub(super) fn sample() -> bool {
    const INTERVAL_MS: u64 = 250;
    if !enabled() || !high_on() || BELOW_MIN_RAM.load(Relaxed) {
        return false;
    }
    let now = crate::host::now_ms();
    let due = NEXT_MS.load(Relaxed);
    if now < due || NEXT_MS.compare_exchange(due, now + INTERVAL_MS, Relaxed, Relaxed).is_err() {
        return false;
    }
    let room = crate::memory::commit::room();
    let reading = (room != crate::memory::commit::Room::UNKNOWN && room.total_mb != 0).then(|| Headroom {
        total_ram: room.total_mb * MB,
        avail_ram: room.available_mb * MB,
        commit: Some(room.margin_mb.saturating_mul(MB)),
    });
    if reading.is_some_and(|r| r.total_ram < MIN_RAM) {
        BELOW_MIN_RAM.store(true, Relaxed);
        publish(None);
        return HIGH.load(Relaxed);
    }
    publish(reading);
    HIGH.load(Relaxed) && !allows_high(reading, true)
}

fn recent_held(age: Duration, under: bool) -> bool {
    under && age < recent::time()
}

impl Store {
    pub(super) fn limit_kept(&mut self) {
        if self.kept_target.is_none() {
            return;
        }
        let (cap, high) = allowance(self.kept_target, reading(), self.kept_high);
        if high != self.kept_high {
            self.kept_high = high;
            HIGH.store(high, Relaxed);
        }
        while self.kept_bytes > cap {
            let oldest = self.kept.first_key_value();
            if oldest.is_some_and(|(_, k)| recent_held(k.at.elapsed(), self.kept_under)) {
                break;
            }
            if self.drop_oldest(self.looked).is_none() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod kept_high_tests {
    use super::*;

    const GIB: u64 = 1 << 30;
    const MIB: u64 = 1 << 20;
    const HEALTHY: Headroom = Headroom { total_ram: 30 * GIB, avail_ram: 8 * GIB, commit: Some(512 * MIB) };

    #[test]
    fn small_targets_keep_the_same_limit_whatever_the_ram() {
        for h in [None, Some(HEALTHY)] {
            assert_eq!(allowance(Some(0), h, false), (128 * MIB, false));
            assert_eq!(allowance(Some(7680 * MIB), h, false), (320 * MIB, false));
            assert_eq!(allowance(Some(12 * GIB), h, true), (512 * MIB, false));
        }
    }

    #[test]
    fn frame_generation_s_margin_costs_an_8_gb_card_at_3x_none_of_its_kept_mips() {
        use crate::memory::card_budget::{Figures, features::with_generated, limits::ACardOf};
        let _card = ACardOf::mib(8192);
        let budget = 7_209 * MIB;
        let kept_by = |each, used| {
            with_generated(each, || {
                let f = Figures { budget, system: budget, used, shared: 0 };
                (f.kept_asked(), f.pressed(false), f.pressed(true), allowance(Some(f.target()), None, false))
            })
        };
        let margin = |each| {
            let target = with_generated(each, || Figures { budget, system: budget, used: 0, shared: 0 }.optional_target());
            (budget - target) / MIB
        };
        assert_eq!([margin(0), margin(1), margin(2)], [512, 609, 673]);
        for used in (5_800..7_300).step_by(50) {
            assert_eq!(kept_by(2, used * MIB), kept_by(0, used * MIB), "{used} MB used");
        }
        let asked = 6_600 * MIB + budget / 16 - 6_697 * MIB;
        assert_eq!(kept_by(2, 6_600 * MIB), (asked, false, true, (6_697 * MIB / 24, false)));
    }

    #[test]
    fn large_targets_ramp_to_a_tenth_up_to_two_gib() {
        let limit = |target| allowance(Some(target), Some(HEALTHY), false);
        assert_eq!(limit(12 * GIB + 1), (512 * MIB, true));
        assert_eq!(limit(15 * GIB), (1536 * MIB, true));
        assert_eq!(limit(20 * GIB), (2048 * MIB, true));
        assert_eq!(limit(u64::MAX), (2048 * MIB, true));
    }

    #[test]
    fn pressure_leaves_the_high_tier_with_hysteresis() {
        let at = |avail, commit, was| allowance(Some(24 * GIB), Some(Headroom { total_ram: 64 * GIB, avail_ram: avail, commit: Some(commit) }), was).1;
        assert!(at(6 * GIB, 256 * MIB, true));
        assert!(!at(6 * GIB, 256 * MIB, false));
        assert!(!at(6 * GIB - 1, 512 * MIB, true));
        assert!(!at(8 * GIB, 256 * MIB - 1, true));
        assert!(!allowance(Some(24 * GIB), None, true).1);
    }
}
