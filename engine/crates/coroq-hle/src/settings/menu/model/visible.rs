// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use super::super::placement;
use super::{Item, card, choices, fg_reason, input_rows::InputRow, launch, locks, option, tell, wanted, word};
use crate::framewarp;
use crate::modules::input::gameinput::{speaker, truekeys};
use crate::settings::bindings::{self, Context};
use crate::settings::profile_text::Speaker;
use crate::settings::switches::{self, Card, FOR_RECONSTRUCTION, LIGHTER_DLSS, SWITCHES};
use crate::settings::{State, padmap, profile, profile_text};
use coroq_gpu::overlay::adapter;
use coroq_gpu::presentation::{
    antilag,
    display::{self, Shape, next_shape, tearing},
    framegen::{
        dlssfg,
        offer::{self, Tier},
        unlocker, xefg,
    },
    hdr, low_latency,
    middle_image::{self, Generated},
    upscale::{
        dlss, fsr, nr, regeneration,
        rr::{self, Reason as RrReason},
    },
};
use coroq_gpu::raytracing::structures;
use coroq_gpu::submission::frame;
use serde_json::Value;

pub(in crate::settings::menu) fn visible(s: &State, item: Item) -> bool {
    offered(s, item) && unmet(s, item).next().is_none()
}

pub(in crate::settings::menu) fn hidden(s: &State, item: Item) -> Option<String> {
    let by = hidden_by(s, item)?;
    let now = choices::choices(s, by)?.value().to_owned();
    Some(tell("menu.hidden", &[&super::label(s, by), &now]))
}

pub(in crate::settings::menu) fn hidden_by(s: &State, item: Item) -> Option<Item> {
    if !offered(s, item) {
        return None;
    }
    let mut first = None;
    for key in unmet(s, item) {
        let by = placement::that_sets(s, key)?;
        if !visible(s, by) {
            hidden_by(s, by)?;
        } else if super::reason(s, by).is_some() {
            return None;
        } else {
            first = first.or(Some(by));
        }
    }
    first
}

fn unmet(s: &State, item: Item) -> impl Iterator<Item = &'static str> {
    let needs = item.id(s).and_then(|id| placement::table().needs.get(id));
    needs.into_iter().flatten().filter(|(key, value)| !met(s, key, value)).map(|&(key, _)| key)
}

pub(super) fn apart(s: &State, item: Item) -> Option<&'static str> {
    let id = item.id(s)?;
    let counts = |by: Item| visible(s, by) && apart(s, by).is_none();
    let rules = placement::table().apart.get(id)?.iter();
    let traces = traced(false, structures::device_tier());
    let paused = |with: &str, at: &Value| with == "frame_generation" && at == "off" && card::generation_paused();
    let lets_go = |with: &str, at: &Value| paused(with, at) || met(s, with, at) && (traces || with != "ray_tracing_mode" || at == "off");
    let mut held = rules.filter(|rule| rule.only.is_none_or(|own| met(s, id, own)) && !rule.at.iter().any(|at| lets_go(rule.with, at)));
    held.find(|rule| !rule.but_with.is_some_and(|what| goes_with(s, what)) && placement::that_sets(s, rule.with).is_some_and(counts))
        .map(|rule| rule.why)
}

fn goes_with(s: &State, what: &str) -> bool {
    match what {
        "generated" => card::generated_with_the_extra_frames() != Generated::Never,
        "generator" => {
            let by = match word(s, "frame_generator") {
                Some("fsr") => dlssfg::Generator::Fsr,
                Some("xess") => dlssfg::Generator::Xess,
                _ => card::generator_by_itself(s),
            };
            let twice = word(s, "frame_generation") == Some("2x");
            card::generated_with_the_extra_frames().goes_with(by, twice, card::takes_the_extra_frames())
        }
        "room" => card::room_beside_a_generator(),
        "neural" => card::neural_with_the_extra_frames(),
        "regeneration" => middle_image::takes_regeneration(),
        _ => false,
    }
}

fn met(s: &State, key: &str, value: &Value) -> bool {
    let off = value == "off";
    match key {
        "upscaler" if off => upscaler(s) == Some("off"),
        "upscaler" if value == "auto" => upscaler(s) != Some("off"),
        "upscaler" => upscaler(s).map_or(value == "dlss", |word| value == word),
        "dlss_mode" => word(s, "upscaler_mode") == value.as_str(),
        "dlss_rr" => value == (rr::asked() && !launch(s).rt_off),
        "fsr_rr" => value == (regeneration::asked() && !launch(s).rt_off),
        "dlss_nr" => switches::of(key).is_some_and(|at| (launch(s).switches[at] == 0) == off),
        "middle_image" | "full_reflections" | "fsr_version" | FOR_RECONSTRUCTION => {
            switches::of(key).is_some_and(|at| value == SWITCHES[at].words[usize::from(launch(s).switches[at])])
        }
        "mfg_unlocker" => value == fg_reason::mfg_unlocker_env().unwrap_or(launch(s).mfg_unlocker),
        "dlss_fg_rtx2030" => value == launch(s).fg_route,
        "frame_generator" => word(s, key) == value.as_str(),
        "frame_generation" => (frame_generation_offered() && word(s, key).is_some_and(|word| word != "off")) != off,
        "ray_tracing_mode" if off => !traced(launch(s).rt_off, structures::device_tier()),
        "ray_tracing_mode" => !launch(s).rt_off,
        "display.hdr" => hdr_shown() != hdr::Mode::Off,
        "display.shape" => match next_shape() {
            Shape::Own | Shape::Tall => false,
            Shape::Screen => display::screen_wide(),
            Shape::Wide21 | Shape::Wide32 => true,
        },
        "display.tearing" => value == tearing::next(),
        "frame_rate_cap" => !limited(s),
        "frame_rate_vrr" => value == frame::vrr_asked(),
        "frame_warp" => value == framewarp::setting(),
        "first_person" => crate::first_person::on(),
        "title_settings.motion_blur" => word(s, "motion_blur") != Some("off"),
        "dualsense.adaptive_triggers" => value == profile::current().dualsense.adaptive_triggers,
        "dualsense.light_bar" => value == profile::current().dualsense.light_bar,
        "dualsense.speaker" => speaker::asked(&profile::current().dualsense) != Speaker::Off,
        _ => true,
    }
}

#[cfg(test)]
thread_local! {
    pub(in crate::settings::menu) static KEPT_BACK: std::cell::Cell<Option<&'static [&'static str]>> = const { std::cell::Cell::new(None) };
}

pub(in crate::settings::menu) fn kept_back(key: &str) -> bool {
    #[cfg(test)]
    if let Some(keys) = KEPT_BACK.get() {
        return keys.contains(&key);
    }
    placement::table().kept_back.contains(key)
}

fn offered(s: &State, item: Item) -> bool {
    match item {
        _ if item.id(s).is_some_and(kept_back) => false,
        Item::Setting(i) => setting(s, i),
        Item::Tearing => tearing::offered(),
        Item::Body(at) => crate::body_shape::BODY[usize::from(at)].on[s.menu.body_who],
        Item::DlssModel => dlss_offered(s),
        Item::FgAuto => frame_generation_offered(),
        Item::CapFrames => (frame_generation_offered() || limited(s)) && frame::cap_frames_offered(),
        Item::DlssRr => regeneration::provider().is_some() || reconstruction_offered(s),
        Item::AntiLag => {
            !low_latency::one_row()
                && card::amd()
                && (card::preview()
                    || antilag::unavailable().is_none()
                    || (antilag::reporting() && antilag::state().is_some()))
        }
        Item::DlssFgRoute => card::route_visible(),
        Item::XefgMfg => xefg_mfg_shown(),
        Item::MfgUnlocker => card::mfg_unlocker_visible(),
        Item::Switch(at) => switch(s, usize::from(at)),
        Item::SimpleClose => profile_text::simple_close_enabled(),
        Item::SimpleTopCenter => profile_text::band_enabled(),
        Item::SimpleBackground => *profile::SIMPLE_BACKGROUND,
        Item::Measure => coroq_gpu::diag::session::available(),
        Item::Limiter => coroq_gpu::overlay::limiter::enabled(),
        Item::NativeKbm => crate::modules::input::gameinput::native::wanted(),
        Item::KeyContext => bindings::contexts_on(),
        Item::PadContext => padmap::contexts_on(),
        Item::Input(InputRow::SprintMode | InputRow::WalkScale | InputRow::AimMode) => {
            s.menu.key_context == Context::OnFoot || !bindings::contexts_on()
        }
        _ => true,
    }
}

fn setting(s: &State, i: usize) -> bool {
    let key = s.opts[i].def.key;
    match key {
        "upscaler_sharpening" => false,
        "frame_generator" => {
            frame_generation_offered()
                && choices::choices(s, Item::Setting(i)).is_some_and(|c| c.names.len() > 1 || card::xess_warped())
        }
        "reflex" => card::latency_visible(),
        _ => !locks::unread(&s.opts[i]),
    }
}

fn upscaler(s: &State) -> Option<&'static str> {
    word(s, "upscaler")
}

fn limited(s: &State) -> bool {
    option(s, "frame_rate").is_some_and(|i| {
        let o = &s.opts[i];
        o.env.is_none() && wanted(s, i).is_some_and(|k| (1.0..1000.).contains(&o.def.choices[k].value))
    })
}

pub(super) fn frame_generation_offered() -> bool {
    dlss::native_at_start()
        || card::preview()
        || (*adapter::ENABLED && xefg::offered().is_some())
        || dlssfg::offered_by(dlssfg::Generator::Dlss).is_ok()
        || dlssfg::offered_by(dlssfg::Generator::Fsr).is_ok()
}

pub(in crate::settings::menu) fn dlss_chosen(s: &State) -> bool {
    dlss_offered(s) && upscaler(s).is_none_or(|word| word == "dlss")
}

fn dlss_offered(s: &State) -> bool {
    option(s, "upscaler").is_some() && card::dlss_lock().is_none()
}

fn reconstruction_offered(s: &State) -> bool {
    dlss_offered(s) && (card::preview() || !matches!(rr::locked(), Some(RrReason::NoDlss | RrReason::ModelMissing)))
}

pub(super) fn hdr_shown() -> hdr::Mode {
    hdr::forced().unwrap_or_else(hdr::next_mode)
}

fn traced(rt_off: bool, tier: Option<i32>) -> bool {
    !rt_off && tier.is_none_or(|tier| tier >= 11)
}

fn shapes_the_rays(key: &str) -> bool {
    const KEYS: [&str; 9] = [
        "rt_hold_frames",
        "rt_tuning",
        "gi_ultra",
        "gi_hold",
        "rt_compact_prebuilt",
        "rt_experimental",
        "rt_probes",
        "hair_shadows",
        "full_reflections",
    ];
    KEYS.contains(&key)
}

fn switch(s: &State, at: usize) -> bool {
    let sw = &SWITCHES[at];
    let applies = match sw.key {
        "rr_raw_shadows" => reconstruction_offered(s) && regeneration::provider().is_none(),
        "truekeys" => truekeys::found(),
        LIGHTER_DLSS => card::lighter_there(),
        key if shapes_the_rays(key) => traced(false, structures::device_tier()),
        _ => true,
    };
    applies && (on_the_card(sw.card) || (sw.key == "fsr_version" && fsr4_beyond_amd(launch(s).switches[at] != 0)))
}

fn fsr4_beyond_amd(chosen: bool) -> bool {
    !card::preview() && (chosen || fsr::fsr4().light)
}

pub(super) fn on_the_card(card: Card) -> bool {
    offered_on(card, card::tier().unwrap_or_else(offer::tier), nr::open_to_rtx40())
}

fn offered_on(card: Card, tier: Tier, neural_on_rtx40: bool) -> bool {
    match card {
        Card::Any => true,
        Card::Amd => tier == Tier::Amd,
        Card::Nvidia => matches!(tier, Tier::Rtx50 | Tier::Rtx40 | Tier::Rtx30 | Tier::Rtx20 | Tier::OtherNvidia),
        Card::Rtx => matches!(tier, Tier::Rtx50 | Tier::Rtx40 | Tier::Rtx30 | Tier::Rtx20),
        Card::Rtx20And30 => matches!(tier, Tier::Rtx30 | Tier::Rtx20),
        Card::Rtx40And50 => tier == Tier::Rtx50 || (tier == Tier::Rtx40 && neural_on_rtx40),
    }
}

fn xefg_mfg_shown() -> bool {
    let family = card::tier().map_or_else(unlocker::family, Tier::word);
    xefg_mfg_row_shown(family) && xefg::unavailable().is_none() && !card::xess_warped()
}

fn xefg_mfg_row_shown(family: &str) -> bool {
    family != "intel"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rays_are_traced_where_the_setting_and_the_card_allow_it() {
        assert!(!traced(true, Some(11)) && !traced(false, Some(10)) && traced(false, Some(11)) && traced(false, None));
    }

    #[test]
    fn the_rows_of_the_rays_are_switches_of_the_file() {
        let keys: Vec<&str> = SWITCHES.iter().map(|sw| sw.key).filter(|key| shapes_the_rays(key)).collect();
        assert_eq!(keys.len(), 9, "{keys:?}");
    }

    #[test]
    fn dlss_5_is_offered_from_an_rtx_40_on_and_only_to_an_rtx_50_by_the_old_rule() {
        let rows: Vec<&str> = SWITCHES.iter().filter(|sw| sw.card == Card::Rtx40And50).map(|sw| sw.key).collect();
        assert!(rows.len() == 11 && rows.iter().all(|key| key.starts_with("dlss_nr")), "{rows:?}");
        let on = |rule: bool| {
            [Tier::Rtx50, Tier::Rtx40, Tier::Rtx30, Tier::Rtx20, Tier::Amd, Tier::Intel, Tier::Unknown]
                .map(|tier| offered_on(Card::Rtx40And50, tier, rule))
        };
        assert_eq!(on(true), [true, true, false, false, false, false, false]);
        assert_eq!(on(false), [true, false, false, false, false, false, false]);
        assert!(offered_on(Card::Any, Tier::Unknown, false) && offered_on(Card::Nvidia, Tier::Rtx20, false));
    }

    #[test]
    fn the_lighter_dlss_is_offered_to_the_cards_without_fp8() {
        let rows: Vec<&str> = SWITCHES.iter().filter(|sw| sw.card == Card::Rtx20And30).map(|sw| sw.key).collect();
        assert_eq!(rows, ["dlss_int8"]);
        let on = [Tier::Rtx50, Tier::Rtx40, Tier::Rtx30, Tier::Rtx20, Tier::OtherNvidia, Tier::Amd, Tier::Intel, Tier::Unknown]
            .map(|tier| offered_on(Card::Rtx20And30, tier, true));
        assert_eq!(on, [false, false, true, true, false, false, false, false]);
    }

    #[test]
    fn the_unlockers_version_is_offered_to_every_card_dlss_generates_frames_on() {
        let rows: Vec<&str> = SWITCHES.iter().filter(|sw| sw.card == Card::Rtx).map(|sw| sw.key).collect();
        assert_eq!(rows, ["mfg_unlocker_version"]);
        let on = [Tier::Rtx50, Tier::Rtx40, Tier::Rtx30, Tier::Rtx20, Tier::OtherNvidia, Tier::Amd, Tier::Intel, Tier::Unknown]
            .map(|tier| offered_on(Card::Rtx, tier, true));
        assert_eq!(on, [true, true, true, true, false, false, false, false]);
    }

    #[test]
    fn the_xess_unlock_is_not_offered_on_intel() {
        assert!(!xefg_mfg_row_shown("intel"));
        assert!(xefg_mfg_row_shown("rtx40"));
    }
}
