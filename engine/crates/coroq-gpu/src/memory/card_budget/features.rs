// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Feature {
    SuperResolution,
    Reconstruction,
    FrameGeneration,
    FrameWarp,
    Neural,
}

const COUNT: usize = 5;

const NAMES: [&str; COUNT] =
    ["DLSS Super Resolution", "Ray Reconstruction", "frame generation", "Frame Warp", "DLSS 5 neural rendering"];

struct Table {
    held: [AtomicU64; COUNT],
    last: [AtomicU64; COUNT],
    whole: [AtomicU64; COUNT],
    asked: [AtomicBool; COUNT],
}

impl Table {
    const fn new() -> Self {
        Self {
            held: [const { AtomicU64::new(0) }; COUNT],
            last: [const { AtomicU64::new(0) }; COUNT],
            whole: [const { AtomicU64::new(0) }; COUNT],
            asked: [const { AtomicBool::new(false) }; COUNT],
        }
    }

    fn add(&self, feature: Feature, bytes: u64) {
        self.held[feature as usize].fetch_add(bytes, Relaxed);
    }

    fn less(&self, feature: Feature, bytes: u64) {
        let held = self.held[feature as usize].fetch_update(Relaxed, Relaxed, |held| Some(held.saturating_sub(bytes)));
        self.whole[feature as usize].fetch_max(held.unwrap_or(0), Relaxed);
    }

    fn less_for_good(&self, feature: Feature, bytes: u64) {
        self.less(feature, bytes);
        let _ = self.whole[feature as usize].fetch_update(Relaxed, Relaxed, |whole| Some(whole.saturating_sub(bytes)));
    }

    fn held(&self) -> [u64; COUNT] {
        self.held.each_ref().map(|bytes| bytes.load(Relaxed))
    }

    fn second(&self, asked: [bool; COUNT]) {
        for (i, (held, asked)) in self.held().into_iter().zip(asked).enumerate() {
            if self.last[i].swap(held, Relaxed) == held && held != 0 {
                self.whole[i].store(held, Relaxed);
            }
            self.asked[i].store(asked, Relaxed);
        }
    }

    fn kept(&self, feature: Feature) -> bool {
        let i = feature as usize;
        self.asked[i].load(Relaxed) && (self.held[i].load(Relaxed) != 0 || self.whole[i].load(Relaxed) != 0)
    }

    fn paused(&self) -> u64 {
        (0..COUNT)
            .filter(|&i| self.asked[i].load(Relaxed))
            .map(|i| self.whole[i].load(Relaxed).saturating_sub(self.held[i].load(Relaxed)))
            .sum()
    }
}

static TABLE: Table = Table::new();

pub(crate) fn add(feature: Feature, bytes: u64) {
    TABLE.add(feature, bytes);
}

pub(crate) fn less(feature: Feature, bytes: u64) {
    TABLE.less(feature, bytes);
}

pub(crate) fn held(feature: Feature) -> u64 {
    TABLE.held[feature as usize].load(Relaxed)
}

pub(crate) struct Held {
    feature: Feature,
    bytes: u64,
    spare: bool,
}

impl Held {
    pub(crate) fn new(feature: Feature, bytes: u64) -> Self {
        add(feature, bytes);
        Self { feature, bytes, spare: false }
    }

    pub(crate) fn is_spare(&mut self) {
        self.spare = true;
    }

    #[cfg(test)]
    pub(crate) fn spare(&self) -> bool {
        self.spare
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if self.spare {
            TABLE.less_for_good(self.feature, self.bytes);
        } else {
            less(self.feature, self.bytes);
        }
    }
}

pub(crate) struct Reported(AtomicU64);

impl Reported {
    pub(crate) const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub(crate) fn set(&self, feature: Feature, bytes: u64) {
        let was = self.0.swap(bytes, Relaxed);
        if bytes >= was {
            add(feature, bytes - was);
        } else {
            less(feature, was - bytes);
        }
    }
}

fn on_of(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_FEATURE_ROOM").ok().as_deref());
        tracing::info!(
            on,
            "card memory: {} (COROQ_FEATURE_ROOM: on unless 0)",
            if on {
                "copies of title memory leave the room of an upscaler, frame generation, Frame Warp or DLSS 5 that is \
                 paused, by what it held, and memory the layer may do without stops earlier with frame generation \
                 asked for, for the burst of a map or its return; the kept mip textures do not count that margin, nor, \
                 on a budget under 10 GB, does what would go to the PC's memory instead"
            } else {
                "nothing is left for a paused feature, and frame generation's return has no margin of its own"
            }
        );
        on
    })
}

pub(super) fn paused() -> u64 {
    if on() { TABLE.paused() } else { 0 }
}

pub(super) fn reconstruction_kept() -> bool {
    on() && TABLE.kept(Feature::Reconstruction)
}

#[cfg(test)]
thread_local! {
    static GENERATED: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn with_generated<T>(each: u32, run: impl FnOnce() -> T) -> T {
    let was = GENERATED.replace(Some(each));
    let result = run();
    GENERATED.set(was);
    result
}

pub(super) fn generated_each() -> u32 {
    #[cfg(test)]
    if let Some(each) = GENERATED.get() {
        return each;
    }
    if on() { crate::presentation::framegen::dlssfg::reserved_each() } else { crate::presentation::framegen::dlssfg::generated_each() }
}

pub(super) fn generation_margin() -> u32 {
    if on() { generated_each() } else { 0 }
}

fn asked() -> [bool; COUNT] {
    use crate::presentation::{framegen::dlssfg, framewarp, upscale};
    let rr = upscale::rr::expected();
    [
        upscale::dlss::upscaler() == upscale::dlss::DLSS && !rr,
        rr,
        dlssfg::reserved_each() > 0,
        framewarp::setting() && !matches!(framewarp::standing(), framewarp::Standing::Unavailable(_)),
        upscale::nr::expected(),
    ]
}

pub(super) fn second() {
    TABLE.second(asked());
    say();
}

const SAY_STEP: u64 = 16 << 20;

fn say() {
    static SAID: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let held = TABLE.held();
    let now = [held.iter().sum::<u64>(), paused()];
    if now.iter().zip(&SAID).all(|(now, said)| now.abs_diff(said.load(Relaxed)) < SAY_STEP) {
        return;
    }
    for (now, said) in now.iter().zip(&SAID) {
        said.store(*now, Relaxed);
    }
    let named = NAMES
        .iter()
        .zip(held)
        .filter(|(_, bytes)| *bytes != 0)
        .map(|(name, bytes)| format!("{name} {} MB", bytes >> 20))
        .collect::<Vec<_>>()
        .join(", ");
    tracing::info!(
        held_mb = now[0] >> 20,
        paused_mb = now[1] >> 20,
        "card memory: the picture's features hold: {} (said when it moves by 16 MB; paused_mb is what copies of title \
         memory leave free for those asked for and paused)",
        if named.is_empty() { "nothing" } else { &named }
    );
}

fn grown(before: [u64; 2], after: [u64; 2]) -> u64 {
    let change = |i: usize| i128::from(after[i]) - i128::from(before[i]);
    u64::try_from(change(0) - change(1)).unwrap_or(0)
}

fn use_and_own(host: &crate::host::Host) -> Option<[u64; 2]> {
    let [card, _] = host.video_memory_groups()?;
    Some([card[1], crate::memory::host_pools::now().total(crate::memory::host_pools::Place::Card)])
}

pub(crate) fn grown_by<T>(host: &crate::host::Host, make: impl FnOnce() -> T) -> (T, u64) {
    let before = use_and_own(host);
    let made = make();
    (made, before.zip(use_and_own(host)).map_or(0, |(before, after)| grown(before, after)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    fn asked(features: &[Feature]) -> [bool; COUNT] {
        let mut asked = [false; COUNT];
        for &feature in features {
            asked[feature as usize] = true;
        }
        asked
    }

    #[test]
    fn a_paused_feature_keeps_the_room_it_held_until_it_is_no_longer_asked_for() {
        let table = Table::new();
        let both = asked(&[Feature::FrameGeneration, Feature::Neural]);
        table.add(Feature::FrameGeneration, 374 * MB);
        table.add(Feature::Neural, 200 * MB);
        table.second(both);
        table.add(Feature::Neural, 400 * MB);
        table.second(both);
        assert_eq!(table.whole[Feature::Neural as usize].load(Relaxed), 0);
        table.second(both);
        assert_eq!(table.paused(), 0);
        table.less(Feature::Neural, 600 * MB);
        assert_eq!(table.paused(), 600 * MB);
        table.add(Feature::Neural, 600 * MB);
        assert_eq!(table.paused(), 0);
        table.less(Feature::Neural, 600 * MB);
        for _ in 0..3 {
            table.second(both);
            assert_eq!(table.paused(), 600 * MB);
        }
        table.less(Feature::FrameGeneration, 374 * MB);
        assert_eq!(table.paused(), 974 * MB);
        table.second(asked(&[Feature::FrameGeneration]));
        assert_eq!(table.paused(), 374 * MB);
        table.second(asked(&[]));
        assert_eq!(table.paused(), 0);
    }

    #[test]
    fn a_size_kept_beside_the_running_one_leaves_no_room_behind_it() {
        let neural = asked(&[Feature::Neural]);
        for (settled, kept_first) in [(true, true), (true, false), (false, true), (false, false)] {
            let table = Table::new();
            table.add(Feature::Neural, 1_000 * MB);
            table.second(neural);
            table.second(neural);
            table.add(Feature::Neural, 800 * MB);
            if settled {
                table.second(neural);
                table.second(neural);
            }
            if kept_first {
                table.less_for_good(Feature::Neural, 800 * MB);
                assert_eq!(table.paused(), 0, "the running one is all there is");
                table.less(Feature::Neural, 1_000 * MB);
            } else {
                table.less(Feature::Neural, 1_000 * MB);
                table.less_for_good(Feature::Neural, 800 * MB);
            }
            assert_eq!(table.paused(), 1_000 * MB, "settled {settled}, kept one first {kept_first}");
        }
    }

    #[test]
    fn ray_reconstruction_counts_through_a_pause_and_stops_counting_once_turned_off() {
        let table = Table::new();
        let rr = asked(&[Feature::Reconstruction]);
        table.second(rr);
        assert!(!table.kept(Feature::Reconstruction), "asked for and never made");
        table.add(Feature::Reconstruction, 609 * MB);
        assert!(table.kept(Feature::Reconstruction));
        table.less(Feature::Reconstruction, 609 * MB);
        table.second(rr);
        assert!(table.kept(Feature::Reconstruction));
        table.second(asked(&[Feature::SuperResolution]));
        assert!(!table.kept(Feature::Reconstruction));
    }

    #[test]
    fn a_feature_made_again_at_another_size_is_measured_anew() {
        let table = Table::new();
        let warp = asked(&[Feature::FrameWarp]);
        table.add(Feature::FrameWarp, 190 * MB);
        table.second(warp);
        table.second(warp);
        table.add(Feature::FrameWarp, 84 * MB);
        table.second(warp);
        table.less(Feature::FrameWarp, 190 * MB);
        assert_eq!(table.paused(), 190 * MB);
        table.second(warp);
        table.second(warp);
        assert_eq!(table.paused(), 0);
        table.less(Feature::FrameWarp, u64::MAX);
        assert_eq!(table.paused(), 84 * MB);
    }

    #[test]
    fn a_feature_s_own_growth_leaves_out_what_the_layer_made_meanwhile() {
        assert_eq!(grown([1_000, 400], [1_700, 500]), 600);
        assert_eq!(grown([1_000, 400], [1_600, 300]), 700);
        assert_eq!(grown([1_000, 400], [900, 400]), 0);
        assert_eq!(grown([1_000, 400], [1_050, 500]), 0);
    }

    #[test]
    fn only_what_costs_no_pc_memory_gives_way_to_frame_generation_on_a_tight_card() {
        use crate::memory::card_budget::{Figures, limits::ACardOf};
        let stops = |budget_mb: u64| {
            let _card = ACardOf::mib(budget_mb);
            let budget = budget_mb * MB;
            let f = Figures { budget, system: budget, used: 0, shared: 0 };
            [0, 2].map(|each| {
                with_generated(each, || [f.target(), f.mapped_target(), f.optional_target()].map(|t| (budget - t) / MB))
            })
        };
        assert_eq!(stops(7_209), [[512, 512, 512], [512, 512, 673]]);
        assert_eq!(stops(10_770), [[673, 673, 673], [673, 784, 784]]);
    }

    #[test]
    fn the_room_is_kept_unless_turned_off() {
        assert!(on_of(None) && on_of(Some("1")) && on_of(Some("")));
        for value in ["0", " off ", "FALSE", "no"] {
            assert!(!on_of(Some(value)), "{value}");
        }
    }
}
