// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::rules;

pub(crate) const MARGIN_MOST: u64 = 1024 << 20;
const SYSTEM_KEEPS: u64 = 768 << 20;
pub(crate) const OTHERS_WINDOW: Duration = Duration::from_secs(10);

pub(crate) fn default_margin(total: u64) -> u64 {
    MARGIN_MOST.min(total / 15)
}

pub(crate) fn margin_of(value: Option<&str>, total: u64) -> Option<u64> {
    margin_or(value, default_margin(total))
}

fn margin_or(value: Option<&str>, unset: u64) -> Option<u64> {
    match value.map(str::trim) {
        Some("0") => None,
        Some(v) => Some(v.parse::<u64>().ok().filter(|&mb| mb > 0).map_or(unset, |mb| mb << 20)),
        None => Some(unset),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Counters {
    Unread,
    Written,
    Obeyed,
}

fn counters_for(value: Option<&str>, uma: Option<bool>, nvml: bool) -> Counters {
    match value.map(str::trim) {
        _ if uma != Some(false) => Counters::Unread,
        Some("1") => Counters::Obeyed,
        Some("0") => Counters::Unread,
        _ if nvml => Counters::Unread,
        _ => Counters::Written,
    }
}

pub(crate) fn counters() -> Counters {
    static USE: std::sync::OnceLock<Counters> = std::sync::OnceLock::new();
    if let Some(&asked) = USE.get() {
        return asked;
    }
    let Some(host) = crate::host::made() else { return Counters::Unread };
    let asked = std::env::var("COROQ_CARD_ROOM_BY_COUNTERS").ok();
    let nvml = crate::memory::ballast::card_memory().is_some();
    *USE.get_or_init(|| counters_for(asked.as_deref(), host.uma(), nvml))
}

pub(crate) fn by_counters() -> bool {
    counters() == Counters::Obeyed
}

pub(crate) fn same_card(nvml_total: u64, dedicated: u64) -> bool {
    dedicated > 0 && nvml_total.abs_diff(dedicated) <= nvml_total.max(dedicated) / 8
}

pub(crate) fn target(total: u64, others: u64, ballast: u64, margin: u64) -> u64 {
    total
        .saturating_sub(others)
        .saturating_sub(ballast)
        .saturating_sub(margin)
}

pub(crate) fn others(nvml_used: u64, ours: u64) -> u64 {
    nvml_used.saturating_sub(ours)
}

pub(crate) fn budget_for(target: u64) -> u64 {
    let small = target < rules::target(rules::SMALL_UNDER);
    let floor = rules::margin_floor(if small { 0 } else { rules::SMALL_UNDER });
    let mut budget = target.saturating_add(target.div_ceil(15).max(floor));
    if small {
        budget = budget.min(rules::SMALL_UNDER - 1);
    }
    for _ in 0..3 {
        if budget > 0 && rules::target(budget - 1) >= target && target > 0 {
            budget -= 1;
        }
    }
    budget
}

pub(crate) fn tense(used: u64, target: u64, margin: u64, was: bool) -> bool {
    if was {
        used.saturating_add(margin / 2) > target
    } else {
        used > target
    }
}

pub(crate) fn bound_of(budget: u64, own: u64, target: u64, tense: bool) -> u64 {
    if tense {
        budget.min(budget_for(target).max(own / 2))
    } else {
        budget
    }
}

#[derive(Default)]
pub(crate) struct Others {
    samples: VecDeque<(Duration, u64)>,
}

impl Others {
    pub(crate) fn push(&mut self, at: Duration, others: u64) -> u64 {
        while self
            .samples
            .front()
            .is_some_and(|s| at.saturating_sub(s.0) >= OTHERS_WINDOW)
        {
            self.samples.pop_front();
        }
        self.samples.push_back((at, others));
        self.samples.iter().map(|s| s.1).max().unwrap_or(others)
    }
}

fn dxgi_bound(budget: u64, own: u64, system: u64, margin: u64) -> u64 {
    if margin == 0 {
        return budget;
    }
    bound_of(budget, own, system.saturating_sub(margin), true)
}

fn dxgi_margin(
    compat: bool,
    vendor: u32,
    dedicated: u64,
    nvml: bool,
    setting: Option<&str>,
) -> u64 {
    if compat
        && vendor == crate::platform::compat::NVIDIA
        && !nvml
        && (1..=8 << 30).contains(&dedicated)
    {
        margin_of(setting, dedicated).unwrap_or(0)
    } else {
        0
    }
}

static DXGI_MARGIN: AtomicU64 = AtomicU64::new(0);

static TARGET: AtomicU64 = AtomicU64::new(0);
static TENSE: AtomicBool = AtomicBool::new(false);
static SEEN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static TENSES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn margin() -> Option<u64> {
    static MARGIN: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    if let Some(&margin) = MARGIN.get() {
        return margin;
    }
    let asked = std::env::var("COROQ_CARD_PHYSICAL_ROOM").ok();
    let dedicated = crate::host::dedicated_memory();
    if dedicated == 0 && asked.as_deref().map(str::trim) != Some("0") {
        return None;
    }
    *MARGIN.get_or_init(|| {
        let card = crate::memory::ballast::card_memory();
        let own = crate::host::card_as::real_memory(dedicated);
        let compat = crate::platform::compat::active();
        let vendor = if compat && dedicated > 0 { crate::host::vendor() } else { 0 };
        let bytes = dxgi_margin(compat, vendor, dedicated, card.is_some(), asked.as_deref());
        if bytes > 0 {
            DXGI_MARGIN.store(bytes, Relaxed);
            tracing::info!(
                margin_mb = bytes >> 20,
                "Host compatibility: NVML unavailable, reserving room below the DXGI budget"
            );
            return None;
        }
        let emulated = crate::memory::ballast::emulated();
        let margin = card.and_then(|(total, _)| {
            let size = if emulated > 0 { total.min(emulated) } else { total };
            margin_of(asked.as_deref(), size).filter(|_| same_card(total, own))
        });
        let why = match (asked.as_deref().map(str::trim), card) {
            (Some("0"), _) => "off (=0)".to_owned(),
            (_, None) => "off: no NVML on this card".to_owned(),
            (_, Some((total, _))) if !same_card(total, own) => format!(
                "off: NVML's first card ({} MB) is not the host's ({} MB)",
                total >> 20,
                own >> 20
            ),
            _ => format!("on, {} MB left free on the card", margin.unwrap_or(0) >> 20),
        };
        tracing::info!(
            "card memory: the physical room {why} (COROQ_CARD_PHYSICAL_ROOM: a margin in MB, 0 off; unset 1024 MB, or \
             a fifteenth of a smaller card): past the card's memory less the other programs' (NVML, {} s window) \
             less the margin, the layer's budget follows that target until the use is half the margin under it",
            window_seconds()
        );
        margin
    })
}

fn window_seconds() -> u64 {
    if *super::hysteresis::ENABLED { 1 } else { OTHERS_WINDOW.as_secs() }
}

struct Told {
    total: u64,
    used: u64,
    others: u64,
    margin: u64,
}

fn whole_card() -> u64 {
    crate::host::card_as::real_memory(crate::host::dedicated_memory())
}

pub(crate) fn room_beside(others: u64) -> [u64; 2] {
    let total = whole_card();
    [target(total, others, crate::memory::ballast::bytes(), SYSTEM_KEEPS), total]
}

fn told_by_counters(ours: u64) -> Option<Told> {
    static MARGIN: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    let total = whole_card();
    let others = crate::memory::resident::others()?;
    let margin = (*MARGIN.get_or_init(|| {
        let margin = margin_or(std::env::var("COROQ_CARD_PHYSICAL_ROOM").ok().as_deref(), SYSTEM_KEEPS);
        tracing::info!(
            "card memory: the physical room {} (COROQ_CARD_PHYSICAL_ROOM), what the other programs hold on the card read \
             from the system's own counters, which every make of card has (COROQ_CARD_ROOM_BY_COUNTERS=1)",
            margin.map_or("off (=0)".to_owned(), |margin| format!("on, {} MB left free on the card", margin >> 20))
        );
        margin
    }))?;
    (total > 0).then(|| Told { total, used: others.saturating_add(ours), others, margin })
}

fn told_by_nvidia(ours: u64) -> Option<Told> {
    let margin = margin()?;
    let (total, used) = crate::memory::ballast::card_memory()?;
    Some(Told { total, used, others: others(used, ours), margin })
}

fn told(ours: u64) -> Option<Told> {
    if counters_answer() { told_by_counters(ours) } else { told_by_nvidia(ours) }
}

pub(crate) fn beside(ours: u64) -> Option<(u64, u64)> {
    told(ours).map(|told| (told.total, told.others))
}

pub(crate) fn free_now() -> Option<u64> {
    let [_, ours, ..] = crate::host::host()?.video_memory()?;
    told(ours).map(|told| told.total.saturating_sub(told.used))
}

fn counters_answer() -> bool {
    by_counters() && !crate::memory::resident::others_lost()
}

fn teller() -> &'static str {
    if counters_answer() { "the system's counters" } else { "NVML" }
}

fn let_go() {
    static SAID: AtomicBool = AtomicBool::new(false);
    if TARGET.swap(0, Relaxed) == 0 {
        return;
    }
    TENSE.store(false, Relaxed);
    SEEN[3].store(0, Relaxed);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            "card memory: the system's counters do not answer any more, so what the other programs hold is not known: \
             the system's budget alone counts, as with COROQ_CARD_ROOM_BY_COUNTERS=0"
        );
    }
}

pub(crate) fn second() {
    static STATE: Mutex<Option<(Instant, Others)>> = Mutex::new(None);
    let Some([_, ours, ..]) = crate::host::host().and_then(|h| h.video_memory()) else {
        return;
    };
    let Some(Told { total, used: every, others: current, margin }) = told(ours) else {
        if by_counters() {
            let_go();
        }
        return;
    };
    let ballast = crate::memory::ballast::bytes();
    let held = {
        let mut state = STATE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (start, others_window) =
            state.get_or_insert_with(|| (Instant::now(), Others::default()));
        if *super::hysteresis::ENABLED {
            current
        } else {
            others_window.push(start.elapsed(), current)
        }
    };
    let target = target(total, held, ballast, margin);
    let used = ours.saturating_sub(ballast);
    let was = TENSE.load(Relaxed);
    let now = tense(used, target, margin, was);
    TARGET.store(target, Relaxed);
    TENSE.store(now, Relaxed);
    for (i, v) in [margin, held, every, total].into_iter().enumerate() {
        SEEN[i].store(v, Relaxed);
    }
    if now {
        TENSES[1].fetch_add(1, Relaxed);
    }
    if now != was {
        if now {
            TENSES[0].fetch_add(1, Relaxed);
        }
        let mb = |b: u64| b >> 20;
        tracing::info!(
            "card memory: physically {}: {} {} of {} MB for every program, the others {} MB (their highest of {} s), \
             this process {} MB; the physical target {} MB ({} MB left free); the layer's budget {} (COROQ_CARD_PHYSICAL_ROOM)",
            if now { "tense" } else { "with room again" },
            teller(),
            mb(every),
            mb(total),
            mb(held),
            window_seconds(),
            mb(used),
            mb(target),
            mb(margin),
            if now {
                format!(
                    "held at {} MB until the use is {} MB under the target",
                    mb(budget_for(target)),
                    mb(margin / 2)
                )
            } else {
                "the system's again".to_owned()
            }
        );
    }
}

pub(crate) fn bound(budget: u64, own: u64, system: u64) -> u64 {
    let target = TARGET.load(Relaxed);
    if target == 0 {
        return dxgi_bound(budget, own, system, DXGI_MARGIN.load(Relaxed));
    }
    bound_of(budget, own, target, TENSE.load(Relaxed))
}

pub(super) fn others_mb() -> Option<u64> {
    (SEEN[3].load(Relaxed) != 0).then(|| SEEN[1].load(Relaxed) >> 20)
}

pub(crate) fn is_tense() -> bool {
    TENSE.load(Relaxed)
}

pub(crate) fn room_for(used: u64, grown: u64, bytes: u64) -> bool {
    let target = TARGET.load(Relaxed);
    target == 0 || used.saturating_add(grown).saturating_add(bytes) <= target
}

pub(crate) fn line() -> String {
    let dxgi = DXGI_MARGIN.load(Relaxed);
    if dxgi != 0 {
        return format!(
            "; Host compatibility: {} MB reserved below DXGI budget (no NVML)",
            dxgi >> 20
        );
    }
    let target = TARGET.load(Relaxed);
    if target == 0 {
        return "; the physical room (COROQ_CARD_PHYSICAL_ROOM) not in effect".to_owned();
    }
    let [margin, others, every, total] = std::array::from_fn(|i| SEEN[i].load(Relaxed) >> 20);
    format!(
        "; the physical room (COROQ_CARD_PHYSICAL_ROOM) {margin} MB: {} {every} of {total} MB, the others {others} \
         MB, the physical target {} MB, {}; tense {} times since the start, {} s in all",
        teller(),
        target >> 20,
        if TENSE.load(Relaxed) {
            "tense"
        } else {
            "with room"
        },
        TENSES[0].load(Relaxed),
        TENSES[1].load(Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn a_small_card_of_any_make_leaves_the_others_and_the_system_their_share() {
        use Counters::*;
        let values = [Some(" 1 "), Some("0"), Some("x"), None];
        assert_eq!(values.map(|v| counters_for(v, Some(false), false)), [Obeyed, Unread, Written, Written]);
        assert_eq!(values.map(|v| counters_for(v, Some(false), true)), [Obeyed, Unread, Unread, Unread], "NVML tells it");
        for chip in [Some(true), None] {
            assert_eq!(values.map(|v| counters_for(v, chip, false)), [Unread; 4], "a chip shares the PC's memory");
        }
        assert_eq!([None, Some("x"), Some("300"), Some("0")].map(|v| margin_or(v, SYSTEM_KEEPS)), [
            Some(768 * MB),
            Some(768 * MB),
            Some(300 * MB),
            None
        ]);
        for dedicated in [5_955, 5_978, 6_029, 6_128].map(|mb| mb * MB) {
            let system = dedicated - 768 * MB;
            for others in [0, 664, 1_500].map(|mb| mb * MB) {
                let room = target(dedicated, others, 0, SYSTEM_KEEPS);
                assert_eq!(room, system - others);
                let own = rules::target(system);
                let tense = tense(own, room, SYSTEM_KEEPS, false);
                assert_eq!(tense, others > 512 * MB, "{} MB of others", others / MB);
                let held = rules::target(bound_of(system, system, room, tense));
                assert_eq!(held, own.min(room), "{} MB of others", others / MB);
            }
        }
    }
}
