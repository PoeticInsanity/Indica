// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) const MARGIN_LEAST: u64 = 256 << 20;
pub(crate) const SMALL_UNDER: u64 = 7680 << 20;

fn floor_for(budget: u64, enabled: bool) -> u64 {
    if enabled && budget < SMALL_UNDER { 512 << 20 } else { MARGIN_LEAST }
}

pub(crate) fn margin_floor(budget: u64) -> u64 {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        flag_on(std::env::var("COROQ_SMALL_CARD_ROOM").ok().as_deref())
    });
    floor_for(budget, *ON)
}

pub(crate) const MARGIN_PART: u64 = 32;
pub(crate) const RESERVE_LEAST: u64 = 256 << 20;
pub(crate) const RESERVE_MOST: u64 = 1 << 30;

pub(crate) fn figures(system: u64, used: u64, ballast: u64, emulated: u64, asked: u64) -> [u64; 3] {
    let (system, used) = (system.saturating_sub(ballast), used.saturating_sub(ballast));
    let system = match emulated {
        0 => system,
        n => system.min(n),
    };
    [capped_budget(system, asked), system, used]
}

pub(crate) fn capped_budget(system: u64, asked: u64) -> u64 {
    if asked == 0 { system } else { system.min(asked) }
}

pub(crate) fn target(budget: u64) -> u64 {
    budget.saturating_sub((budget / 16).max(margin_floor(budget)))
}

pub(crate) fn reserve(budget: u64) -> u64 {
    (budget / 16).clamp(RESERVE_LEAST, RESERVE_MOST)
}

pub(crate) fn margin(budget: u64) -> u64 {
    (budget / MARGIN_PART).max(margin_floor(budget)).min(budget)
}

pub(crate) fn ceiling(budget: u64) -> u64 {
    budget - margin(budget)
}

pub(crate) fn optional_fits(used: u64, placed: u64, bytes: u64, budget: u64, margin: u64) -> bool {
    used.saturating_add(placed).saturating_add(bytes) <= budget.saturating_sub(margin)
}

pub(crate) fn place_ceiling(budget: u64) -> u64 {
    budget / 10 * 8
}

const GENERATION_LEAST: u64 = 384 << 20;
const GENERATION_STEP: u64 = 64 << 20;

pub(crate) fn optional_target(budget: u64, target: u64, generated_each: u32) -> u64 {
    if generated_each == 0 {
        return target;
    }
    let burst = GENERATION_LEAST + GENERATION_STEP * u64::from(generated_each - 1);
    target.min(budget.saturating_sub(budget / MARGIN_PART).saturating_sub(burst))
}

pub(crate) fn copy_placement_cap(budget: u64, upscaler: bool, paused: u64, reserve: Option<u64>) -> u64 {
    let room = match reserve {
        Some(0) => return place_ceiling(budget),
        Some(bytes) => bytes,
        None if budget >= CAP_UNDER => paused,
        None if upscaler => paused.max(768 << 20),
        None => paused.max(512 << 20),
    };
    place_ceiling(budget).saturating_sub(room).max(budget / 2)
}

pub(crate) fn shared_pressed(used: u64, budget: u64, was: bool) -> bool {
    let pct: u64 = if was { 75 } else { 80 };
    budget != 0 && u128::from(used) * 100 >= u128::from(budget) * u128::from(pct)
}

pub(crate) fn may_place(used: u64, placed: u64, bytes: u64, budget: u64, margin: u64, cap: u64) -> bool {
    used.saturating_add(placed).saturating_add(bytes) <= cap && optional_fits(used, placed, bytes, budget, margin)
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    #[test]
    fn copies_leave_room_for_the_upscaler_on_tight_cards() {
        let gib = 1u64 << 30;
        let tight = 7 * gib;
        assert_eq!(copy_placement_cap(tight, false, 0, None), tight / 10 * 8 - (512 << 20));
        assert_eq!(copy_placement_cap(tight, true, 0, None), tight / 10 * 8 - (768 << 20));
        assert_eq!(copy_placement_cap(tight, true, 0, Some(0)), tight / 10 * 8);
        assert_eq!(copy_placement_cap(tight, false, 0, Some(256 << 20)), tight / 10 * 8 - (256 << 20));
        assert_eq!(copy_placement_cap(16 * gib, true, 0, None), 16 * gib / 10 * 8);
        assert_eq!(copy_placement_cap(gib, true, 0, None), gib / 2);
    }

    #[test]
    fn copies_leave_the_room_of_a_paused_feature_on_every_card() {
        let (gib, mb) = (1u64 << 30, 1u64 << 20);
        for budget in [11 * gib, 15 * gib, 24 * gib] {
            let base = budget / 10 * 8;
            assert_eq!(copy_placement_cap(budget, true, 588 * mb, None), base - 588 * mb);
            assert_eq!(copy_placement_cap(budget, true, 588 * mb, Some(0)), base);
            assert_eq!(copy_placement_cap(budget, true, 588 * mb, Some(gib)), base - gib);
        }
        let tight = 7 * gib;
        assert_eq!(copy_placement_cap(tight, true, 588 * mb, None), copy_placement_cap(tight, true, 0, None));
        assert_eq!(copy_placement_cap(tight, false, 588 * mb, None), tight / 10 * 8 - 588 * mb);
        assert_eq!(copy_placement_cap(tight, true, 900 * mb, None), tight / 10 * 8 - 900 * mb);
        assert_eq!(copy_placement_cap(tight, true, 4 * gib, None), tight / 2);
    }

    #[test]
    fn frame_generation_s_margin_is_not_added_to_a_wider_one() {
        let mb = 1u64 << 20;
        let margins = |budget_mb: u64| {
            let budget = budget_mb * mb;
            [0, 1, 2, 3].map(|each| (budget - optional_target(budget, target(budget), each)) / mb)
        };
        assert_eq!(margins(7_209), [512, 609, 673, 737]);
        assert_eq!(margins(10_770), [673, 720, 784, 848]);
        assert_eq!(margins(15_209), [950, 950, 950, 987]);
        let wide = 24 * 1024 * mb;
        assert_eq!(optional_target(wide, wide - 2048 * mb, 3), wide - 2048 * mb);
        assert_eq!(optional_target(300 * mb, target(300 * mb), 1), 0);
    }

    #[test]
    fn shared_memory_presses_at_80_percent_and_eases_under_75() {
        let budget = 100 << 20;
        assert!(!shared_pressed(budget / 100 * 79, budget, false));
        assert!(shared_pressed(budget / 100 * 80, budget, false));
        assert!(shared_pressed(budget / 100 * 76, budget, true));
        assert!(!shared_pressed(budget / 100 * 74, budget, true));
        assert!(!shared_pressed(u64::MAX, 0, true));
    }

    #[test]
    fn launch_cap_can_only_lower_a_known_budget() {
        let gib = 1u64 << 30;
        assert_eq!(capped_budget(0, 7 * gib), 0);
        assert_eq!(capped_budget(14 * gib, 0), 14 * gib);
        assert_eq!(capped_budget(14 * gib, 7 * gib), 7 * gib);
        assert_eq!(capped_budget(7 * gib, 14 * gib), 7 * gib);
    }

    #[test]
    fn placement_counts_use_placed_and_the_request_against_the_cap() {
        let budget = 6 << 30;
        let cap = copy_placement_cap(budget, false, 0, None);
        let margin = margin(budget);
        assert!(may_place(cap - (2 << 20), 1 << 20, 1 << 20, budget, margin, cap));
        assert!(!may_place(cap - (2 << 20), 1 << 20, (1 << 20) + 1, budget, margin, cap));
    }
}

pub(crate) const SPARSE_PCT: u64 = 25;

pub(crate) const EVACUATE_BYTES: u64 = 16 << 20;
pub(crate) const EVACUATE_MOVES: usize = 32;

pub(crate) fn evacuate_fits(copied: u64, moves: usize, bytes: u64) -> bool {
    moves < EVACUATE_MOVES && copied.saturating_add(bytes) <= EVACUATE_BYTES
}

pub(crate) fn evacuate_first<T: Copy>(heaps: &[(T, u64, u64)]) -> Option<T> {
    heaps.iter().filter(|h| sparse(h.1, h.2)).min_by_key(|h| h.1).map(|h| h.0)
}

pub(crate) fn sparse(live: u64, size: u64) -> bool {
    size > 0 && u128::from(live) * 100 <= u128::from(size) * u128::from(SPARSE_PCT)
}

pub(crate) fn claim(counter: &std::sync::atomic::AtomicU64, bytes: u64, fits: impl Fn(u64) -> bool) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    counter.fetch_update(Relaxed, Relaxed, |held| fits(held).then_some(held.saturating_add(bytes))).is_ok()
}

pub(crate) fn release(counter: &std::sync::atomic::AtomicU64, bytes: u64) {
    use std::sync::atomic::Ordering::Relaxed;
    let _ = counter.fetch_update(Relaxed, Relaxed, |held| Some(held.saturating_sub(bytes)));
}

pub(crate) fn may_grow(used: u64, grown: u64, bytes: u64, target: u64) -> bool {
    u128::from(used) + u128::from(grown) + u128::from(bytes) <= u128::from(target)
}

pub(crate) fn kept_asked(used: u64, reserve: u64, target: u64) -> u64 {
    (used + reserve).saturating_sub(target)
}

pub(crate) fn pressed(used: u64, target: u64, reserve: u64, was: bool) -> bool {
    if used > target {
        true
    } else if used + reserve < target {
        false
    } else {
        was
    }
}

pub(crate) fn hold_recent(used: u64, budget: u64, margin: u64) -> bool {
    used <= budget.saturating_sub(margin)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CapRule {
    Off,
    On,
    ByBudget,
}

pub(crate) const CAP_DEFAULT: CapRule = CapRule::On;

pub(crate) const GATE_SMALL_HEAP: u64 = 32 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grow {
    Fits,
    Small,
    Pc,
    Past,
}

pub(crate) fn gate_route(
    fits: bool,
    small_fits: bool,
    small_budget: bool,
    len: u64,
    geometry: bool,
    geometry_in_pc: bool,
) -> Grow {
    if fits {
        Grow::Fits
    } else if small_budget && len <= GATE_SMALL_HEAP && small_fits {
        Grow::Small
    } else if geometry && geometry_in_pc {
        Grow::Pc
    } else {
        Grow::Past
    }
}

pub(crate) const CAP_UNDER: u64 = 10_240 << 20;

pub(crate) const LEVELS_FROM: u64 = 7 << 30;

pub(crate) const LEVELS_DEFAULT: CapRule = CapRule::ByBudget;

pub(crate) fn levels_on(rule: CapRule, card: u64, six_gb: bool) -> bool {
    match rule {
        CapRule::Off => false,
        CapRule::On => true,
        CapRule::ByBudget => six_gb || card >= LEVELS_FROM,
    }
}

pub(crate) fn six_gb(value: Option<&str>, card: u64) -> bool {
    flag_on(value) && (1..LEVELS_FROM).contains(&card)
}

const TEN_GB: u64 = 10 << 30;

pub(crate) fn up_to_ten_gb(card: u64) -> bool {
    (1..=TEN_GB).contains(&card)
}

#[cfg(test)]
#[test]
fn a_card_of_ten_gigabytes_or_less_is_told_from_a_larger_one() {
    let mb = 1u64 << 20;
    for card in [4_095, 6_029, 8_188, 8_192, 10_053, 10_221, 10_240] {
        assert!(up_to_ten_gb(card * mb), "{card}");
    }
    for card in [0, 11_003, 11_994, 12_288, 15_977, 16_384, 24_564] {
        assert!(!up_to_ten_gb(card * mb), "{card}");
    }
}

#[cfg(test)]
#[test]
fn a_card_under_seven_gigabytes_has_rules_of_its_own_and_no_other_card_does() {
    let mb = 1u64 << 20;
    for (card, own) in [(0, false), (4_096, true), (4_520, true), (5_955, true), (6_029, true), (7_167, true)] {
        assert_eq!(six_gb(None, card * mb), own, "{card}");
        assert!(!six_gb(Some("0"), card * mb));
    }
    for card in [7_168, 7_209, 8_192, 12_288, 16_384] {
        assert!(!six_gb(None, card * mb) && !six_gb(Some("1"), card * mb), "{card}");
        assert!(levels_on(CapRule::ByBudget, card * mb, false));
    }
    assert!(levels_on(CapRule::ByBudget, 5_955 * mb, true) && !levels_on(CapRule::ByBudget, 5_955 * mb, false));
    assert!(!levels_on(CapRule::Off, 5_955 * mb, true) && levels_on(CapRule::On, 5_955 * mb, false));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Level {
    Top,
    Middle,
    Normal,
    Low,
    Lower,
    Minimum,
}

impl Level {
    pub(crate) fn priority(self) -> u32 {
        self.among(super::levels::by_class())
    }

    pub(crate) fn among(self, by_class: bool) -> u32 {
        match self {
            Level::Top if by_class => 0xa002_0000,
            Level::Top => 0xa001_0000,
            Level::Middle if by_class => 0xa001_0000,
            Level::Middle => 0x8c00_0000,
            Level::Normal => 0x7800_0000,
            Level::Low => 0x5000_0000,
            Level::Lower => 0x3c00_0000,
            Level::Minimum => 0x2800_0000,
        }
    }
}

pub(crate) fn cold_heap(taken: u64, kept: u64, target: bool) -> bool {
    !target && taken > 0 && kept >= taken
}

pub(crate) const GRAIN_DEFAULT: CapRule = CapRule::ByBudget;

pub(crate) const GRAIN_BLOCKS: [u64; 5] = [32 << 20, 32 << 20, 8 << 20, 8 << 20, 16 << 20];

pub(crate) const WASTE_SLACK: u64 = 64 << 20;

pub(crate) fn waste_ok(held: u64, live: u64, block: u64) -> bool {
    held.saturating_add(block) <= live.saturating_mul(2).saturating_add(WASTE_SLACK)
}

pub(crate) fn cap_rule_of(value: Option<&str>, default: CapRule) -> CapRule {
    match value.map(str::trim) {
        Some("1") => CapRule::On,
        Some("0") => CapRule::Off,
        Some(v) if v.eq_ignore_ascii_case("auto") => CapRule::ByBudget,
        _ => default,
    }
}

pub(crate) fn flag_on(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub(crate) fn heap_room(real_size: bool, block: u64, real: Option<u64>) -> u64 {
    if real_size { block.max(real.unwrap_or(0)) } else { block }
}

pub(crate) fn cap_on(rule: CapRule, budget: u64) -> bool {
    match rule {
        CapRule::Off => false,
        CapRule::On => true,
        CapRule::ByBudget => budget < CAP_UNDER,
    }
}

pub(crate) fn past_cap(used: u64, budget: u64) -> u64 {
    used.saturating_sub(ceiling(budget))
}

pub(crate) const DRAIN_ON_PCT: u64 = 90;
pub(crate) const DRAIN_OFF_PCT: u64 = 85;

pub(crate) fn drain_pressed(used: u64, budget: u64, was: bool) -> bool {
    if budget == 0 {
        return false;
    }
    let share = |pct: u64| (u128::from(budget) * u128::from(pct) / 100) as u64;
    if used >= share(DRAIN_ON_PCT) {
        true
    } else if used < share(DRAIN_OFF_PCT) {
        false
    } else {
        was
    }
}

pub(crate) fn drain_k(used: u64, budget: u64) -> usize {
    if used >= budget { 2 } else { 1 }
}

pub(crate) fn draining<T>(mut heaps: Vec<(u64, T)>, k: usize) -> Vec<T> {
    heaps.sort_by_key(|h| h.0);
    heaps.into_iter().take(k).map(|h| h.1).collect()
}

pub(crate) struct WholeHeap<T> {
    pub(crate) kept: u64,
    pub(crate) size: u64,
    pub(crate) name: T,
}

pub(crate) fn whole_heaps<T>(mut whole: Vec<WholeHeap<T>>, asked: u64) -> Vec<T> {
    whole.sort_by_key(|w| w.kept);
    let mut freed = 0u64;
    let mut out = Vec::new();
    for heap in whole {
        if freed >= asked {
            break;
        }
        freed = freed.saturating_add(heap.size);
        out.push(heap.name);
    }
    out
}

#[cfg(test)]
mod whole_heaps_tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn heaps_go_until_what_was_asked_is_back_the_emptiest_first() {
        let heaps = || [(7, 8), (3, 16), (8, 8), (1, 32), (6, 8)].map(|(kept, size)| WholeHeap { kept: kept * MB, size: size * MB, name: kept });
        let gone = |asked: u64| whole_heaps(heaps().into(), asked * MB);
        assert_eq!((gone(0), gone(1), gone(32)), (vec![], vec![1], vec![1]));
        assert_eq!((gone(33), gone(48), gone(49)), (vec![1, 3], vec![1, 3], vec![1, 3, 6]));
        assert_eq!(gone(1_000), [1, 3, 6, 7, 8]);
    }
}
