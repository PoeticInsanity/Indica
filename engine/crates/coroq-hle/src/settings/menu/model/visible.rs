// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::placement;
use super::{Item, card, choices, fg_reason, input_rows::InputRow, launch, locks, option, tell, wanted, word};
use crate::framewarp;
use crate::modules::input::gameinput::truekeys;
use crate::settings::bindings::{self, Context};
use crate::settings::switches::{self, Card, SWITCHES};
use crate::settings::{State, padmap, profile, profile_text};
use coroq_gpu::overlay::adapter;
use coroq_gpu::presentation::{
    antilag,
    display::{self, Shape, next_shape, tearing},
    framegen::{
        dlssfg,
        offer::{self, Tier},
        unlocker, xefg, xefg_mfg,
    },
    hdr, low_latency,
    upscale::{
        dlss, fsr, nr, regeneration,
        rr::{self, Reason as RrReason},
    },
};
use coroq_gpu::raytracing::structures;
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

fn met(s: &State, key: &str, value: &Value) -> bool {
    let off = value == "off";
    match key {
        "upscaler" if off => upscaler(s) == Some("off"),
        "upscaler" if value == "auto" => upscaler(s) != Some("off"),
        "upscaler" => upscaler(s).map_or(value == "dlss", |word| value == word),
        "dlss_mode" => word(s, "upscaler_mode") == value.as_str(),
        "dlss_nr" => switches::of("dlss_nr").is_some_and(|main| launch(s).switches[main] != 0),
        "ray_tracing_mode" if off => !traced(launch(s).rt_off, structures::device_tier()),
        "ray_tracing_mode" => !launch(s).rt_off,
        "display.hdr" => hdr_shown() != hdr::Mode::Off,
        "display.shape" => match next_shape() {
            Shape::Own => false,
            Shape::Screen => display::screen_wide(),
            Shape::Wide21 | Shape::Wide32 => true,
        },
        "frame_warp" => framewarp::setting(),
        "first_person" => crate::first_person::on(),
        "title_settings.motion_blur" => word(s, "motion_blur") != Some("off"),
        _ => true,
    }
}

fn offered(s: &State, item: Item) -> bool {
    match item {
        Item::Setting(i) => setting(s, i),
        Item::Tearing => tearing::offered(),
        Item::DlssModel => dlss_offered(s),
        Item::FgAuto => frame_generation_offered(),
        Item::CapFrames => (frame_generation_offered() || limited(s)) && coroq_gpu::submission::frame::cap_frames_offered(),
        Item::DlssRr => regeneration::provider().is_some() || reconstruction_offered(s),
        Item::AntiLag => {
            !low_latency::one_row()
                && card::amd()
                && (card::preview()
                    || antilag::unavailable().is_none()
                    || (antilag::reporting() && antilag::state().is_some()))
        }
        Item::DlssFgRoute => card::route_visible(),
        Item::XefgMfg => xefg_mfg_shown() && xefg_mfg_applies(word(s, "frame_generator") == Some("xess")),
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
    const KEYS: [&str; 8] = [
        "rt_hold_frames",
        "rt_tuning",
        "gi_ultra",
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
        key if shapes_the_rays(key) => traced(false, structures::device_tier()),
        _ => true,
    };
    applies && (on_the_card(sw.card) || (sw.key == "fsr_version" && fsr4_beyond_amd(launch(s).switches[at] != 0)))
}

fn fsr4_beyond_amd(chosen: bool) -> bool {
    !card::preview() && (chosen || fsr::fsr4().light)
}

fn on_the_card(card: Card) -> bool {
    offered_on(card, card::tier().unwrap_or_else(offer::tier), nr::open_to_rtx40())
}

fn offered_on(card: Card, tier: Tier, neural_on_rtx40: bool) -> bool {
    match card {
        Card::Any => true,
        Card::Amd => tier == Tier::Amd,
        Card::Nvidia => matches!(tier, Tier::Rtx50 | Tier::Rtx40 | Tier::Rtx30 | Tier::Rtx20 | Tier::OtherNvidia),
        Card::Rtx40And50 => tier == Tier::Rtx50 || (tier == Tier::Rtx40 && neural_on_rtx40),
    }
}

fn xefg_mfg_shown() -> bool {
    if !xefg_mfg::offered_to_players() && !fg_reason::xefg_mfg_env() {
        return false;
    }
    if let Some(tier) = card::tier() {
        return xefg_mfg_row_shown(tier.word()) && xefg::unavailable().is_none();
    }
    xefg_mfg_row_shown(unlocker::family())
}

fn xefg_mfg_row_shown(family: &str) -> bool {
    family != "intel"
}

fn xefg_mfg_applies(picked: bool) -> bool {
    xefg_mfg_applies_of(picked, xefg::asked(), xefg_row_any())
}

fn xefg_mfg_applies_of(picked: bool, in_force: bool, any: bool) -> bool {
    any || picked || in_force
}

fn xefg_row_any() -> bool {
    static ANY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ANY.get_or_init(|| std::env::var("COROQ_XEFG_ROW_ANY").is_ok_and(|v| v.trim() == "1"))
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
        assert_eq!(keys.len(), 8, "{keys:?}");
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
    fn the_xess_unlock_is_offered_with_its_generator_and_not_on_intel() {
        assert!(!xefg_mfg_row_shown("intel"));
        assert!(xefg_mfg_row_shown("rtx40"));
        assert!(xefg_mfg_applies_of(true, false, false));
        assert!(xefg_mfg_applies_of(false, true, false));
        assert!(xefg_mfg_applies_of(false, false, true));
        assert!(!xefg_mfg_applies_of(false, false, false));
    }
}
