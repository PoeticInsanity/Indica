// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use super::{Item, card, input_rows::InputRow, launch, sharpening, sizes, word};
use crate::framewarp;
use crate::modules::input::gameinput::{pad_effects::limiter, speaker, touch_map_hooked, touch_map_waits};
use crate::settings::{State, editor, effects, frame_warp_at_start, profile, switches};
use coroq_game::settings::{TakesEffect, Target};
use coroq_gpu::overlay::menu::Timing;
use coroq_gpu::presentation::{
    display::{self, tearing},
    hdr,
};

pub(in crate::settings::menu) fn heavy(s: &State, i: usize) -> bool {
    let o = &s.opts[i];
    match o.when(s.live) {
        TakesEffect::Reset => true,
        TakesEffect::Now => matches!(o.def.target, Target::FrameGeneration | Target::FrameGenerator),
        TakesEffect::Start(_) => false,
    }
}

fn setting(s: &State, i: usize) -> Timing {
    let o = &s.opts[i];
    if card::latency_waiting(s, i) {
        return Timing::Launch;
    }
    match o.when(s.live) {
        TakesEffect::Start(_) => Timing::Launch,
        _ if heavy(s, i) => Timing::Pause,
        _ => Timing::Live,
    }
}

fn at_once(key: &str, neural_next: bool, lighter_next: bool, extra_next: bool) -> bool {
    let next = match key {
        switches::LIGHTER_DLSS => lighter_next,
        switches::EXTRA_IMAGE => extra_next,
        switches::EXTRA_IMAGE_STEPS | switches::GRAIN_FILTER => false,
        _ => neural_next,
    };
    switches::live(key) && !next
}

pub(in crate::settings) fn acts_at_once() -> impl Fn(&str) -> bool {
    let (neural_next, lighter_next, extra_next) = (card::neural_waits(), card::lighter_waits(), card::extra_image_waits());
    move |key| at_once(key, neural_next, lighter_next, extra_next)
}

fn switch(at: u8) -> Timing {
    if acts_at_once()(switches::SWITCHES[usize::from(at)].key) { Timing::Live } else { Timing::Launch }
}

pub(super) fn members(at: u8) -> impl Iterator<Item = usize> {
    super::placement::table().together[usize::from(at)].levels.iter().take(1).flat_map(|level| level.values.iter().map(|&(i, _)| i))
}

pub(in crate::settings::menu) fn latest(all: impl Iterator<Item = Timing>) -> Timing {
    all.max_by_key(|timing| match timing {
        Timing::None => 0,
        Timing::Live => 1,
        Timing::Pause => 2,
        Timing::Launch => 3,
    })
    .unwrap_or_default()
}

pub(in crate::settings::menu) fn timing(s: &State, item: Item) -> Timing {
    match item {
        Item::Title(_) | Item::Fold(_) | Item::Picker | Item::Limiter | Item::KeyContext | Item::PadContext | Item::Restart | Item::About(_) | Item::BodyWho
        | Item::AchFilter | Item::AchTrophy | Item::AchEntry(_) | Item::AchInfo(_) => Timing::None,
        Item::Setting(i) => setting(s, i),
        Item::FrameWarp | Item::FrameWarpReach | Item::FrameWarpEdges if card::warp_waits() => Timing::Launch,
        Item::Sharpening if for_launch(s, item) => Timing::Launch,
        Item::Together(at) => latest(members(at).map(|i| setting(s, i))),
        Item::ScreenEffect(at) if effects::live_row(usize::from(at)) => Timing::Live,
        Item::Switch(at) => switch(at),
        Item::ScreenEffect(_)
        | Item::Tearing
        | Item::Shape
        | Item::WideUi
        | Item::Hdr
        | Item::HdrPeak
        | Item::HdrBlack
        | Item::Console
        | Item::DlssModel
        | Item::Vram
        | Item::AliasShare
        | Item::TextureBudget
        | Item::RayTracing
        | Item::RtOffLight
        | Item::DlssFgRoute
        | Item::XefgMfg
        | Item::MfgUnlocker
        | Item::Cores
        | Item::Ecores
        | Item::PipelineWorkers
        | Item::KeepAwake
        | Item::Dlc
        | Item::DlcAddon(_) => Timing::Launch,
        Item::Input(InputRow::TouchMap) if touch_map_hooked() != Some(true) => Timing::Launch,
        Item::Input(InputRow::Speaker) if !speaker::placed() => Timing::Launch,
        Item::Input(InputRow::SpeedLimiter) if !limiter::placed() => Timing::Launch,
        _ => Timing::Live,
    }
}

pub(in crate::settings::menu) fn waits(s: &State, item: Item) -> Timing {
    match item {
        Item::Setting(i) if s.menu.staged.get(i).is_some() => Timing::Pause,
        Item::Together(at) => latest(members(at).map(|i| waits(s, Item::Setting(i)))),
        _ if for_launch(s, item) => Timing::Launch,
        _ => Timing::None,
    }
}

fn for_launch(s: &State, item: Item) -> bool {
    let (l, start) = (launch(s), editor::startup());
    match item {
        Item::Setting(i) => {
            let o = &s.opts[i];
            if card::latency_waiting(s, i) {
                return l.vendor_latency != start.vendor_latency;
            }
            o.waits_for_launch(s.live) || matches!(o.def.target, Target::OutputSize { .. }) && sizes::waits()
        }
        Item::Sharpening => {
            word(s, "upscaler") == Some("fsr") && sharpening::fsr_switch().is_some_and(|at| l.switches[at] != start.switches[at])
        }
        Item::DlssModel => l.preset != start.preset,
        Item::Vram => l.limit != start.limit,
        Item::TextureBudget => l.texture_budget != start.texture_budget,
        Item::AliasShare => l.alias_share != start.alias_share,
        Item::DlssFgRoute => l.fg_route != start.fg_route,
        Item::XefgMfg => l.xefg_mfg != start.xefg_mfg,
        Item::FrameWarp => card::warp_waits() && framewarp::setting() != frame_warp_at_start(),
        Item::FrameWarpReach => card::warp_waits() && framewarp::reach() != crate::settings::graphics::warp_shape_at_start().0,
        Item::FrameWarpEdges => card::warp_waits() && framewarp::edges() != crate::settings::graphics::warp_shape_at_start().1,
        Item::RayTracing => l.rt_off != start.rt_off,
        Item::RtOffLight => l.light_off != start.light_off,
        Item::ScreenEffect(at) => {
            let at = usize::from(at);
            l.effects_off[at] != start.effects_off[at] && !effects::live_row(at)
        }
        Item::MfgUnlocker => l.mfg_unlocker != start.mfg_unlocker,
        Item::Cores => l.placement != start.placement,
        Item::Ecores => l.ecores != start.ecores,
        Item::PipelineWorkers => l.workers != start.workers,
        Item::KeepAwake => l.keep_awake_off != start.keep_awake_off,
        Item::Switch(at) => {
            l.switches[usize::from(at)] != start.switches[usize::from(at)] && timing(s, item) == Timing::Launch
        }
        Item::Console => l.series_s() != start.series_s(),
        Item::Tearing => tearing::next() != tearing::current(),
        Item::Shape => display::next_shape() != display::shape(),
        Item::WideUi => display::next_wide_ui() != display::wide_ui(),
        Item::Hdr => hdr::next_mode() != hdr::chosen().0,
        Item::HdrPeak => hdr::next_peak() != hdr::chosen().1,
        Item::HdrBlack => hdr::next_black() != hdr::chosen_tone().1,
        Item::Dlc => profile::current().dlc.enabled != crate::modules::online::xstore::dlc_at_start().enabled,
        Item::DlcAddon(at) => {
            let (file, start) = (profile::current().dlc, crate::modules::online::xstore::dlc_at_start());
            file.off.get(usize::from(at)) != start.off.get(usize::from(at))
        }
        Item::Input(InputRow::TouchMap) => touch_map_waits(&profile::current().dualsense),
        Item::Input(InputRow::Speaker) => speaker::waits(&profile::current().dualsense),
        Item::Input(InputRow::SpeedLimiter) => limiter::waits(&profile::current().dualsense),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::placement;
    use super::*;
    use coroq_game::settings::PLAYER_OPTIONS;

    #[test]
    fn the_contract_names_the_rows_of_ours_that_pause_the_picture() {
        let pauses = PLAYER_OPTIONS.iter().filter(|def| {
            !def.target.writes_guest_block()
                && (def.when == TakesEffect::Reset || matches!(def.target, Target::FrameGeneration | Target::FrameGenerator))
        });
        let mut ours: Vec<&str> = pauses.map(|def| def.key).collect();
        let mut said: Vec<&str> = placement::words(&placement::contract()["menu"]["pause"]).collect();
        ours.sort_unstable();
        said.sort_unstable();
        assert_eq!(ours, said);
    }

    #[test]
    fn what_the_title_reads_only_at_a_start_waits_for_the_next_launch() {
        let keys = [
            "async_compute_enabled",
            "hair_gpu_memory_budget",
            "lens_flares_screen_res_div_exponent",
            "ped_prop_max_texture_quality",
            "shadow_alpha_shadow_quality",
            "vehicle_hd_count",
            "vrs_enabled",
        ];
        for key in keys {
            let def = PLAYER_OPTIONS.iter().find(|def| def.key == key).unwrap();
            assert!(matches!(def.when, TakesEffect::Start(_)), "{key} acts at the next launch");
        }
    }

    #[test]
    fn dlss_5_applies_at_once_unless_the_card_needs_it_from_the_start() {
        assert_eq!([false, true].map(|next| at_once("dlss_nr", next, false, false)), [true, false]);
        assert_eq!([false, true].map(|next| at_once("dlss_nr_scale", next, false, false)), [true, false]);
        assert_eq!([false, true].map(|next| at_once("dlss_int8", false, next, false)), [true, false]);
        assert_eq!([false, true].map(|next| at_once("middle_image", false, false, next)), [true, false]);
        assert_eq!([false, true].map(|next| at_once("middle_image_steps", next, next, next)), [true; 2]);
        assert_eq!([false, true].map(|next| at_once("rr_grain_filter", next, next, next)), [true; 2]);
        assert_eq!([false, true].map(|next| at_once("render_grid", next, next, next)), [false; 2]);
    }
}
