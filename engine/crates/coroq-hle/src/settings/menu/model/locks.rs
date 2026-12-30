// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use super::choices::{self, Entry};
use super::sizes::{self, Size, Way};
use super::{Item, card, facts, fg_reason, input_rows, launch, option, placement, size_words, tell, tr, visible};
use crate::modules::input::gameinput::{haptics_switched_off, kbm_ignore, mouse, pad_effects, speaker, touch_map_hooked, truekeys};
use crate::modules::media::{audio, audio_endpoint};
use crate::modules::online::xstore;
use crate::modules::system::{lifecycle::awake, placement as cores, priority};
use crate::population;
use crate::settings::bindings::Action;
use crate::settings::switches::{self, FOR_RECONSTRUCTION, SWITCHES};
use crate::settings::levels;
use crate::settings::{
    Opt, State, draw_distance_live, editor, output_starts, pool_can_be_sized, profile, quality_held,
};
use coroq_game::settings::{Target, unpack_size};
use coroq_gpu::device::console::{self, Console};
use coroq_gpu::memory::{card_budget, pager::texture_budget};
use coroq_gpu::overlay::{self, adapter};
use coroq_gpu::presentation::{
    antilag,
    color_filter::{self, Held},
    display::{self, Shape, WideUi, tearing},
    framegen::{automatic, dlssfg, xefg},
    hdr, reflex,
    upscale::{
        dlss,
        ffx::{FSR4_REFUSED, Fsr4},
        fsr, refusal, regeneration,
        rr::{self, Reason as RrReason, beer},
    },
};
use coroq_gpu::raytracing::structures::{self, Standing};
use coroq_gpu::submission::frame;
use coroq_gpu::textures::{anisotropy, sharpness};

fn set_by(what: &str) -> String {
    tell("menu.status.forced", &[what])
}

pub(super) fn refused(why: &str) -> String {
    tr(match refusal::id_of(why) {
        refusal::DRIVER => "fg.why.driver_too_old",
        refusal::CARD => "menu.dlss_rr.why.not_available",
        refusal::BUILD => "menu.world.unavailable",
        _ => "menu.sw.dlss_nr.state.ended",
    })
}

fn given(var: &str) -> bool {
    std::env::var_os(var).is_some()
}

pub(super) fn unread(o: &Opt) -> bool {
    o.def.about.contains("no reader")
}

fn with_truekeys(item: Item) -> Option<&'static str> {
    use input_rows::InputRow::{
        BumperYaw, LeftCurve, LeftStick, LightBrightness, LightRest, RightCurve, RightStick, Speaker, SpeakerPhone, SpeakerRadio,
        SpeakerVolume, SpeedLimiter, TouchMap, Touchpad, TriggerVibration, WantedStars,
    };
    match item {
        Item::Input(LeftStick | LeftCurve | RightStick | RightCurve | Touchpad | TouchMap | WantedStars | TriggerVibration) => None,
        Item::Input(SpeedLimiter | LightRest | LightBrightness | Speaker | SpeakerVolume | SpeakerPhone | SpeakerRadio) => None,
        Item::Input(BumperYaw) => Some("menu.sw.truekeys.aside"),
        Item::Input(_)
        | Item::Bind(_)
        | Item::KeyContext
        | Item::KeyLayout
        | Item::NativeKbm
        | Item::ResetKeys
        | Item::IgnoreKbm
        | Item::MouseEnabled
        | Item::MouseSensitivity
        | Item::MouseInvert
        | Item::WheelInvert
        | Item::WheelZoom
        | Item::VehicleCamera
        | Item::Prompts => Some("menu.sw.truekeys.has_it"),
        _ => None,
    }
}

pub(in crate::settings::menu) fn reason(s: &State, item: Item) -> Option<String> {
    fixed(s, item).or_else(|| visible::apart(s, item).map(tr))
}

pub(in crate::settings::menu) fn fixed(s: &State, item: Item) -> Option<String> {
    if let Some(why) = with_truekeys(item).filter(|_| truekeys::has_the_keys()) {
        return Some(tr(why));
    }
    let hooked = |there: bool| (!there && !card::preview()).then(|| tr("menu.world.unavailable"));
    match item {
        Item::Setting(i) => setting(s, i).or_else(|| {
            let held = s.opts[i].def.key == levels::REFLECTION_RAYS.key() && beer::armed();
            held.then(|| tr("title.reflection_rays.why"))
        }),
        Item::Together(at) => {
            let levels = &placement::table().together[usize::from(at)].levels;
            levels.first()?.values.iter().find_map(|&(i, _)| setting(s, i))
        }
        Item::Sharpening => option(s, "upscaler_sharpening").and_then(|i| setting(s, i)),
        Item::Tearing => tearing::forced().map(|_| set_by("COROQ_PRESENT_TEARING")),
        Item::Shape if !display::shapes_given() => Some(set_by(display::SHAPES_SERIES_S)),
        Item::Shape | Item::WideUi if !pool_can_be_sized() && !card::preview() => Some(not_available()),
        Item::WideUi => {
            let forced = std::env::var("COROQ_WIDE_UI").is_ok_and(|v| WideUi::of_word(&v).is_some());
            forced.then(|| set_by("COROQ_WIDE_UI"))
        }
        Item::Hdr => hdr::forced().map(|_| set_by(hdr::SWITCH)),
        Item::ColorFilter => filter_lock(color_filter::forced().is_some(), color_filter::held()),
        Item::HdrLook => look_lock(hdr::look_forced().is_some(), hdr::look_failed()),
        Item::HdrPeak => hdr::peak_forced().map(|_| set_by(hdr::PEAK_SWITCH)),
        Item::HdrPaper => hdr::paper_forced().map(|_| set_by(hdr::UI_SWITCH)),
        Item::Console => {
            editor::CONSOLE_FIXED.load(std::sync::atomic::Ordering::Relaxed).then(|| set_by("--console"))
        }
        Item::DlssModel if given("COROQ_DLSS_PRESET") => Some(set_by("COROQ_DLSS_PRESET")),
        Item::DlssModel if card::preview() => None,
        Item::DlssModel => dlss::not_offered(1).map(refused),
        Item::Vram => card_budget::budget_fixed().then(card::forced_budget),
        Item::AliasShare => given("COROQ_ALIAS_SHARE").then(|| set_by("COROQ_ALIAS_SHARE")),
        Item::TextureBudget => texture_budget::forced().map(|_| set_by(texture_budget::ENV)),
        Item::Anisotropy => anisotropy::forced().map(|_| set_by(anisotropy::SWITCH)),
        Item::TextureSharpness => sharpness::forced().map(|_| set_by(sharpness::SWITCH)),
        Item::RayTracing => matches!(structures::standing(), Standing::BelowTier11(_)).then(|| tr("menu.rt.no_dxr")),
        Item::ScreenEffect(at) => screen_effect(at),
        Item::FgAuto => automatic::forced().map(|_| set_by("COROQ_FG_AUTO")),
        Item::CapFrames => frame::cap_frames_forced().map(|_| set_by("COROQ_FPS_CAP_DISPLAYED")),
        Item::DlssRr => reconstruction(s),
        Item::AntiLag => antilag::state().filter(|state| state.locked()).map(|state| match state {
            antilag::State::Bypassed => set_by("COROQ_ANTILAG2=0"),
            state => tr(state.label()),
        }),
        Item::DlssFgRoute => fg_reason::fg_route_env().map(|_| set_by(fg_reason::FG_ROUTE_ENV)),
        Item::XefgMfg => fg_reason::xefg_mfg_env().map(|_| set_by(fg_reason::XEFG_MFG_ENV)),
        Item::MfgUnlocker => fg_reason::mfg_unlocker_env().map(|_| set_by(fg_reason::MFG_UNLOCKER_ENV)),
        Item::FirstPerson | Item::FirstPersonFov => hooked(crate::first_person::hooked()),
        Item::FovOnFoot | Item::FovVehicle => hooked(crate::camera_fov::hooked()),
        Item::Body(_) | Item::BodyReset => hooked(crate::body_shape::hooked()),
        Item::RainFix => {
            hooked(crate::rain_fix::hooked()).or_else(|| crate::rain_fix::forced().map(|_| set_by(crate::rain_fix::ENV)))
        }
        Item::Priority => priority::forced().map(|_| set_by(priority::SWITCH)),
        Item::Cores => cores::forced().map(|_| set_by("COROQ_CORES")),
        Item::Ecores => {
            coroq_gpu::platform::processors::background_forced().map(|_| set_by("COROQ_ECORE_BACKGROUND"))
        }
        Item::PipelineWorkers => coroq_gpu::pipeline::workers_forced().map(|_| set_by("COROQ_PIPELINE_WORKERS")),
        Item::KeepAwake => awake::forced().map(|_| set_by("COROQ_KEEP_AWAKE")),
        Item::Switch(_) if choices::own_file_alone(item) && fg_reason::mfg_unlocker_env() == Some(false) => {
            Some(set_by(fg_reason::MFG_UNLOCKER_ENV))
        }
        Item::Switch(at) if SWITCHES[usize::from(at)].key == FOR_RECONSTRUCTION => {
            let never = rr::locked().filter(|reason| !card::preview() && never_on_this_pc(*reason));
            let why = || never.and_then(facts::reconstruction_key).map(tr);
            choices::switch_forced(usize::from(at)).map(set_by).or_else(why)
        }
        Item::Switch(at) => choices::switch_forced(usize::from(at)).map(set_by),
        Item::SimpleBackground | Item::Opacity => (!overlay::blends()).then(|| tr("ui.blend_missing")),
        Item::PrepOverlay => overlay::prep_override().map(|_| set_by("COROQ_PREP_OVERLAY")),
        Item::Bind(_) | Item::ResetKeys | Item::KeyLayout | Item::KeyContext => {
            profile::KEYS_FIXED.then(|| set_by("COROQ_KEY_BINDINGS")).or_else(|| dlss5_key().filter(|_| item == Item::Bind(Action::Dlss5)))
        }
        Item::PadButton(_) | Item::ResetPad | Item::PadContext => profile::PAD_FIXED.then(|| set_by("COROQ_PAD_MAP")),
        Item::IgnoreKbm => kbm_ignore::forced().map(|_| set_by("COROQ_KBM_IGNORE")),
        Item::MouseEnabled => mouse::forced_by_switch().then(|| set_by("COROQ_MOUSE")),
        Item::WheelZoom => mouse::zoom::forced_by_switch().then(|| set_by("COROQ_WHEEL_ZOOM")),
        Item::Prompts => {
            std::env::var("COROQ_PS_PROMPTS").is_ok_and(|v| v.trim() == "0").then(|| set_by("COROQ_PS_PROMPTS"))
        }
        Item::PadTriggers | Item::PadIntensity | Item::PadLight => pad_effects::off().then(|| set_by("COROQ_PAD_EFFECTS")),
        Item::PadHaptics | Item::PadVibration => haptics_switched_off().then(|| set_by("COROQ_DUALSENSE_HAPTICS")),
        Item::Input(input_rows::InputRow::TouchMap) if touch_map_hooked() == Some(false) => Some(tr("menu.world.unavailable")),
        Item::Input(input_rows::InputRow::Speaker) if speaker::refused() => Some(tr("menu.world.unavailable")),
        Item::Input(input_rows::InputRow::SpeedLimiter) if pad_effects::limiter::refused() => Some(tr("menu.world.unavailable")),
        Item::Input(row) => input_rows::lock(row).map(set_by),
        Item::SoundDevice | Item::SoundVolume | Item::SoundMute | Item::SoundChannels => {
            (!audio_endpoint::on() && !card::preview()).then(|| tell("audio.needs_switch", &["COROQ_AUDIO_PROXY=1"]))
        }
        Item::SoundLatency => (!audio::v2_on() && !card::preview()).then(|| tell("audio.needs_switch", &["COROQ_XMA_V2=1"])),
        Item::Dlc | Item::DlcAddon(_) if xstore::dlc_forced().is_some() => Some(set_by("COROQ_DLC")),
        Item::DlcAddon(_) => (!profile::current().dlc.enabled).then(|| tr("menu.dlc.all_off")),
        _ => None,
    }
}

pub(in crate::settings::menu) fn dlss5_key() -> Option<String> {
    let at = switches::of("dlss_nr")?;
    if !visible::on_the_card(SWITCHES[at].card) {
        return Some(tr("bind.Dlss5.why"));
    }
    choices::switch_forced(at).map(set_by)
}

fn screen_effect(at: u8) -> Option<String> {
    let effect = editor::SCREEN_EFFECTS[usize::from(at)].1;
    if matches!(effect, crate::settings::effects::Effect::Timecycle(_)) && !crate::screen_fx::hooked() && !card::preview() {
        return Some(tr("menu.world.unavailable"));
    }
    let name = effect.switch_name();
    given_as(std::env::var(name).ok().as_deref()).then(|| set_by(name))
}

fn given_as(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim(), "0" | "1"))
}

fn reconstruction(s: &State) -> Option<String> {
    let next_without_rays = launch(s).rt_off;
    if regeneration::provider().is_some() {
        if regeneration::forced().is_some() {
            return Some(set_by("COROQ_FSR_RR"));
        }
        if regeneration::asked() {
            return None;
        }
        if regeneration::failed() || dlss::applied().0 != "fsr" {
            return Some(tr("menu.fsr_rr.inactive"));
        }
        let without_rays = next_without_rays || !matches!(structures::standing(), Standing::On);
        return without_rays.then(|| tr("menu.dlss_rr.why.rt_off"));
    }
    let running = rr::locked().filter(|_| !card::preview());
    reconstruction_lock(rr::forced(), running.or(next_without_rays.then_some(RrReason::RtOff)))
}

fn never_on_this_pc(reason: RrReason) -> bool {
    matches!(reason, RrReason::NoDlss | RrReason::DriverOld | RrReason::ModelMissing | RrReason::NotAvailable)
}

fn filter_lock(forced: bool, held: Option<Held>) -> Option<String> {
    if held == Some(Held::Refused) {
        return Some(tr("menu.color_filter.refused"));
    }
    forced.then(|| set_by(color_filter::SWITCH))
}

fn look_lock(forced: bool, failed: bool) -> Option<String> {
    if failed {
        return Some(tr("menu.hdr_look.failed"));
    }
    forced.then(|| set_by(hdr::LOOK_SWITCH))
}

fn reconstruction_lock(forced: Option<bool>, locked: Option<RrReason>) -> Option<String> {
    if forced.is_some() {
        return Some(set_by("COROQ_DLSS_RR"));
    }
    locked.map(|reason| facts::reconstruction_key(reason).map_or_else(|| refused(reason.english()), tr))
}

fn absent(key: &str) -> Option<&'static str> {
    let row = placement::table().absent.get(key)?;
    row.card.is_none_or(card::lacks).then_some(row.why)
}

fn setting(s: &State, i: usize) -> Option<String> {
    let o = &s.opts[i];
    if let Some(why) = absent(o.def.key) {
        return Some(tr(why));
    }
    let maker = (o.def.target == Target::Reflex).then(card::latency_row).flatten();
    if let Some(row) = maker.filter(|_| card::latency_beside().is_none())
        && let Some(lock) = card::latency_lock(row)
    {
        return Some(lock);
    }
    if o.def.key == "taa" && dlss::answers() {
        return Some(dlss::title_aa_in_place_of().map_or_else(|| tr("menu.taa.required"), facts::title_aa));
    }
    if let Some(var) = o.def.env.filter(|_| o.env.is_some()) {
        return Some(set_by(var));
    }
    if o.def.target.writes_guest_block() && s.manager.is_none() && !quality_held(o.def.key) && !card::preview() {
        return Some(tr("panel.title_missing"));
    }
    let world = |there: bool| (!there && !card::preview()).then(|| tr("menu.world.unavailable"));
    match o.def.target {
        Target::FrameGeneration | Target::FrameGenerator if !visible::frame_generation_offered() => {
            fg_reason::none_offered().or_else(|| dlssfg::offered().err().map(|own| refused(&own)))
        }
        Target::Upscaler | Target::UpscalerScale | Target::RenderScale | Target::Sharpening
            if !card::preview()
                && dlss::not_offered(1).is_some()
                && dlss::not_offered(2).is_some()
                && (!*adapter::ENABLED || dlss::not_offered(3).is_some()) =>
        {
            dlss::not_offered(1).map(refused)
        }
        Target::Reflex if maker.is_none() && !card::preview() => reflex::unavailable().map(refused),
        Target::CrowdDensity => world(population::available(population::Group::Crowd)),
        Target::TrafficDensity => world(population::available(population::Group::Traffic)),
        Target::DrawDistance => world(draw_distance_live(s)),
        Target::OutputSize { .. } if !display::wide_lines() && sizes::planned().stage.is_some() => {
            Some(tell("resolution.screen", &[&tr(super::words::shape_key(display::next_shape()))]))
        }
        _ => None,
    }
}

fn not_available() -> String {
    tell("resolution.unavailable", &[console::current().name()])
}

fn untested() -> String {
    tell("resolution.untested", &[console::current().name()])
}

pub(in crate::settings::menu) fn choice_reason(s: &State, item: Item, k: usize) -> Option<String> {
    match item {
        Item::Setting(i) => entry_reason(s, i, *choices::offered(s, i).get(k)?),
        Item::Together(at) => {
            let level = placement::table().together[usize::from(at)].levels.get(k)?;
            level.values.iter().find_map(|&(i, k)| setting_choice(s, i, k))
        }
        Item::Body(at) => {
            let (part, who) = (usize::from(at), s.menu.body_who);
            let (now, to) = (crate::body_shape::percent(who, part), k as i16 - crate::body_shape::BODY[part].limit);
            (to.abs() > crate::body_shape::limit(who, part) && to.abs() >= now.abs()).then(|| tr("candybody.limit"))
        }
        Item::Shape => Shape::ALL.get(k).is_some_and(|shape| !shape.verified()).then(untested),
        Item::Switch(at) if SWITCHES[usize::from(at)].key == "fsr_version" => {
            let word = SWITCHES[usize::from(at)].words.get(choices::stored(item, k))?;
            fsr4_missing(&fsr::fsr4(), word).then(|| tr("menu.dlss_rr.why.not_available"))
        }
        _ => None,
    }
}

fn fsr4_missing(now: &Fsr4, word: &str) -> bool {
    let here = match word {
        "4" => now.offered,
        "4-light" => now.light,
        _ => return false,
    };
    now.served.is_some() && now.reason_id != Some(FSR4_REFUSED) && !here
}

pub(in crate::settings::menu) fn entry_reason(s: &State, i: usize, entry: Entry) -> Option<String> {
    match entry {
        Entry::Choice(k) | Entry::Size(Size { way: Way::Listed(k), .. }) => setting_choice(s, i, k),
        Entry::Size(_) => None,
        Entry::Maker => card::latency_beside().and_then(card::latency_lock),
        Entry::UltraQuality => {
            let scale = option(s, "render_scale")?;
            let k = s.opts[scale].def.choices.iter().position(|c| c.text == choices::ULTRA_QUALITY)?;
            setting(s, scale).or_else(|| setting_choice(s, scale, k))
        }
    }
}

pub(in crate::settings::menu) fn setting_choice(s: &State, i: usize, index: usize) -> Option<String> {
    let o = &s.opts[i];
    let value = o.def.choices.get(index)?.value;
    let v = value as u32;
    match o.def.target {
        Target::Reflex if v == 1 => card::latency_beside().and_then(card::own_wait_lock),
        Target::Reflex if v == 2 && card::latency_row().is_some_and(|row| !row.boost()) => Some(tr("menu.latency.no_boost")),
        Target::Reflex if v == 0 && card::reflex_held_on(s) => Some(tr("menu.reflex.with_fg")),
        Target::OutputSize { .. } if !output_starts(value) && !card::preview() => Some(not_available()),
        Target::OutputSize { .. } => {
            let (w, h) = unpack_size(value);
            (!coroq_game::output::verified(console::current() == Console::SeriesS, [w, h])).then(untested)
        }
        Target::Upscaler if card::preview() => (v == 1).then(card::dlss_lock).flatten(),
        Target::Upscaler if v == 1 => card::dlss_lock().or_else(|| dlss::not_offered(v).map(refused)),
        Target::Upscaler if v != 0 => dlss::not_offered(v).map(refused),
        Target::UpscalerScale if value > f64::from(dlss::most_scale()) + 1e-6 => {
            Some(tell("upscaler.dlaa_held", &[&size_words(super::render_size(1.0))]))
        }
        Target::RenderScale if value > f64::from(dlss::most_scale()) + 1e-6 => {
            Some(tell("upscaler.scale_held", &[&choices::percent((f64::from(dlss::most_scale()) * 100.0).round())]))
        }
        Target::FrameGenerator if v == 3 && card::xess_warped() => Some(tr("fg.why.frame_warp")),
        Target::FrameGenerator if card::preview() => match v {
            1 => card::generator_lock(s),
            2 => (card::route_visible() && card::route_next(s)).then(|| tr("fg.route.fsr_off")),
            _ => None,
        },
        Target::FrameGenerator if v == 1 && card::tier().is_some() => card::generator_lock(s).or_else(|| {
            if dlss::native_at_start() { None } else { fg_reason::dlss_locked() }
        }),
        Target::FrameGeneration if card::preview() || dlss::native_at_start() => card::unprobed_multiplier(s, v),
        Target::FrameGenerator if dlss::native_at_start() => None,
        Target::FrameGenerator if v == 1 => fg_reason::dlss_locked(),
        Target::FrameGenerator if v == 3 => xefg::unavailable().map(refused),
        Target::FrameGenerator => dlssfg::offered_by(dlssfg::Generator::Fsr)
            .err()
            .map(|own| fg_reason::generator_reason(dlssfg::Generator::Fsr).unwrap_or_else(|| refused(&own))),
        Target::FrameGeneration if v > 0 => fg_reason::multiplier_reason(s, v),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upscaler_that_is_not_there_says_why_in_the_players_language() {
        let said = ["DLSS needs a newer driver", "the card does not run XeSS (it needs Shader Model 6.4)", "no import ffxQuery", "0xbad00001"].map(refused);
        for (at, one) in said.iter().enumerate() {
            assert!(!one.is_empty() && !one.contains("0x") && !one.contains("import"), "{one}");
            assert!(said[..at].iter().all(|other| other != one), "{one}");
        }
    }

    #[test]
    fn a_model_of_fsr_4_the_card_cannot_run_is_not_offered() {
        let here = |offered, light, served: Option<&str>, reason_id| Fsr4 {
            offered,
            light,
            advised: None,
            served: served.map(str::to_owned),
            reason_id,
        };
        let missing = |now: &Fsr4| ["auto", "4", "4-light", "3.1"].map(|word| fsr4_missing(now, word));
        assert_eq!(missing(&here(true, true, Some("3.1.6"), None)), [false; 4], "RX 6000 and 7000");
        assert_eq!(missing(&here(true, false, Some("4.1.2"), None)), [false, false, true, false], "RX 9000");
        assert_eq!(missing(&here(false, true, Some("3.1.6"), Some("not_offered"))), [false, true, false, false], "GeForce, Arc");
        assert_eq!(missing(&here(false, false, Some("3.1.6"), Some("not_offered"))), [false, true, true, false], "RX 5000");
        assert_eq!(missing(&here(false, false, Some("3.1.6"), Some(FSR4_REFUSED))), [false; 4], "a newer driver may take it");
        assert_eq!(missing(&here(false, false, None, None)), [false; 4], "FSR has not run yet");
    }

    #[test]
    fn only_a_plain_switch_locks_an_effect() {
        assert!(given_as(Some("0")) && given_as(Some(" 1 ")));
        assert!(!given_as(Some("auto")) && !given_as(None));
    }

    #[test]
    fn a_look_that_cannot_be_drawn_says_so_before_anything_else() {
        assert_eq!(look_lock(false, false), None);
        assert!(look_lock(true, false).is_some_and(|said| said.contains(hdr::LOOK_SWITCH)));
        let failed = Some(tr("menu.hdr_look.failed"));
        assert!(failed.as_ref().is_some_and(|said| !said.is_empty()));
        assert_eq!([look_lock(false, true), look_lock(true, true)], [failed.clone(), failed]);
    }

    #[test]
    fn a_color_filter_that_is_refused_says_so_before_anything_else() {
        for held in [None, Some(Held::Interface)] {
            assert_eq!(filter_lock(false, held), None);
            assert!(filter_lock(true, held).is_some_and(|said| said.contains(color_filter::SWITCH)));
        }
        let refused = Some(tr("menu.color_filter.refused"));
        assert!(refused.as_ref().is_some_and(|said| !said.is_empty()));
        assert_eq!([false, true].map(|forced| filter_lock(forced, Some(Held::Refused))), [refused.clone(), refused]);
    }

    #[test]
    fn ray_reconstruction_says_why_it_is_locked() {
        assert!(reconstruction_lock(Some(true), None).is_some_and(|said| said.contains("COROQ_DLSS_RR")));
        assert_eq!(reconstruction_lock(None, None), None);
        assert!(reconstruction_lock(None, Some(RrReason::RtOff)).is_some());
        for reason in RrReason::ALL {
            let said = facts::reconstruction_key(reason).map(|key| (key, tr(key)));
            assert!(said.is_none_or(|(key, said)| said != key && !said.is_empty()), "{reason:?}");
        }
        let later = facts::reconstruction_key(RrReason::AskedAgain);
        assert!(later.is_some() && later != facts::reconstruction_key(RrReason::CreateFailed));
    }
}
