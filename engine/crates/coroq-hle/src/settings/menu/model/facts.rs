// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use super::choices::{self, Entry};
use super::{
    Item, Look, card, fg_reason, number, option, placement, render_size, sentences, size_words, tell, tr, visible, wanted, words,
};
use crate::framewarp;
use crate::modules::input::gameinput::{Charge, Link, PadStatus, pad_status, truekeys};
use crate::modules::media::audio_start;
use crate::settings::switches::{self, EXTRA_IMAGE, FOR_RECONSTRUCTION, GRAIN_FILTER, LIGHTER_DLSS, SWITCHES, UNLOCKER_VERSION};
use crate::settings::{Opt, State, lang, output_unchosen, retail_caps};
use coroq_game::settings::Target;
use coroq_gpu::device::console::{self, Console};
use coroq_gpu::memory::card_budget::{self, small_profile};
use coroq_gpu::overlay::{ExtraImage, Named, adapter, menu::Timing};
use coroq_gpu::presentation::{
    antilag,
    color_filter::{self, Held},
    display::{self, Output, Shape, WideUi},
    framegen::{
        automatic, dlssfg,
        offer::{self, Multiplier, Tier},
        unlocker,
    },
    hdr,
    low_latency::Row,
    middle_image::{self, GivesWay, Stopped},
    reflex,
    upscale::{
        dlss,
        ffx::{FSR4_NOT_OFFERED, FSR4_REFUSED, Fsr4},
        fsr, int8, nr,
        regeneration::{self, KeptOut},
        rr::{self, Reason as RrReason, beer},
    },
};
use coroq_gpu::raytracing::structures::{Standing, standing};
use coroq_gpu::submission::frame;

pub(in crate::settings::menu) fn facts(s: &State, item: Item) -> Vec<String> {
    let mut said = Vec::new();
    match item {
        Item::Fold(at) if matches!(placement::table().groups[usize::from(at)].name, "sticks" | "dualsense" | "pad_buttons") => {
            said.push(pad_status().map_or_else(|| tr("menu.pad.none"), pad_words));
        }
        Item::Setting(i) => match s.opts[i].def.target {
            Target::Upscaler => {
                upscaler(s, &mut said);
                said.extend(without_dlss(s, i));
            }
            Target::UpscalerScale => {
                said.extend(advised_mode(s, i));
                said.extend(held());
            }
            Target::RenderScale => said.extend(held()),
            Target::TextureDetail => said.extend(small_card(small_profile::lowering())),
            Target::Reflex if reflex::xell_takes_over_with_xess() => said.push(tr("menu.xell.with_xess")),
            Target::Reflex if card::reflex_held_on(s) => said.push(tr("menu.reflex.with_fg")),
            Target::Reflex => {
                let kept_out = card::latency_beside().filter(|&row| card::latency_on(s, i) && card::latency_by_maker(s, row));
                said.extend(kept_out.and_then(card::latency_lock));
                said.extend(card::own_wait_held_on(s, i).then(|| tr("menu.latency.with_fg")));
                said.extend((card::latency_row() == Some(Row::AntiLag)).then(anti_lag).into_iter().flatten());
            }
            Target::FrameGeneration => generation(s, i, &mut said),
            Target::FrameGenerator => {
                said.extend(without_dlss(s, i));
                said.extend(card::xess_warped().then(|| tell("fg.why.generator", &["XeSS", &tr("fg.why.frame_warp")])));
            }
            _ if s.opts[i].def.key == "frame_rate" => said.extend(rates(s, i)),
            _ if s.opts[i].def.key == "hdr_peak_brightness" => said.extend(over_the_screen(s, i)),
            _ => said.extend(ceiling(s, i)),
        },
        Item::DlssModel => {
            let table = matches!(super::editor::PRESETS[super::launch(s).preset], "default" | "recommended");
            let expected = dlss::expected_default_preset().filter(|_| table);
            said.extend(expected.map(|expected| tell("panel.help.dlss_preset_expected", &[&expected.to_string()])));
        }
        Item::Console => said.extend(card::under_ten_gb().then(|| tr("panel.help.console_small_card"))),
        Item::Vram => said.extend(budget()),
        Item::Body(at) => said.extend(crate::body_shape::status(s.menu.body_who, usize::from(at)).map(tr)),
        Item::Fx(0) => said.extend(crate::candyfx::status().map(tr)),
        Item::Shape => said.push(shape(s, display::next_shape())),
        Item::ColorFilter => {
            said.extend((color_filter::held() == Some(Held::Interface)).then(|| tr("menu.color_filter.interface")));
        }
        Item::Hdr => screen(display::output_space(), hdr::screen_hdr(), hdr::output_refused(), &mut said),
        Item::RayTracing => {
            let running = standing();
            if running == Standing::SetupFailed {
                said.push(tr("menu.rt.failed"));
            }
            if rt_off_note(!super::launch(s).rt_off, running, std::env::var("COROQ_RT_OFF_NOTE").ok().as_deref()) {
                said.push(tr("menu.rt.off_note"));
            }
        }
        Item::DlssRr => said.extend(reconstruction(s)),
        Item::AntiLag => said.extend(anti_lag()),
        Item::FrameWarp if !card::warp_waits() => {
            let now = framewarp::standing_in_play();
            said.extend((now != framewarp::Standing::Off).then(|| tr(&format!("menu.frame_warp.state.{}", now.word()))));
        }
        Item::FgAuto => {
            let now = automatic::report();
            if now.state == automatic::State::Suspended {
                said.push(suspended(now.reason, now.base_fps));
            }
        }
        Item::DlssFgRoute => {
            said.extend(fg_reason::route_fallback_text());
            said.extend(card::route_warped(s).then(|| tr("fg.why.frame_warp")));
        }
        Item::SoundDevice => {
            let unplugged = choices::choices(s, item).filter(|outputs| outputs.now.is_none());
            said.extend(unplugged.map(|outputs| outputs.value().to_owned()));
            said.extend(audio_start::why(tell));
        }
        Item::Switch(at) if SWITCHES[usize::from(at)].key == "dlss_nr" => {
            neural(&mut said);
            let unofficial = nr::unofficial().unwrap_or_else(|| card::tier() == Some(Tier::Rtx40));
            said.extend(unofficial.then(|| tr("menu.sw.dlss_nr.rtx40")));
        }
        Item::Switch(at) if SWITCHES[usize::from(at)].key == LIGHTER_DLSS => said.extend(lighter(&int8::state()).map(tr)),
        Item::Switch(at) if SWITCHES[usize::from(at)].key == UNLOCKER_VERSION => {
            let picked = SWITCHES[usize::from(at)].words[usize::from(super::launch(s).switches[usize::from(at)])];
            said.extend(card::release_given_up().filter(|_| picked == "auto").map(|release| match release {
                unlocker::OWN => tr("menu.sw.mfg_unlocker_version.own.given_up"),
                _ => tell("menu.sw.mfg_unlocker_version.given_up", &[release]),
            }));
            let own = card::own_unlocker().filter(|_| picked == unlocker::OWN);
            let aside = own.is_some() && card::streamline_presents_instead();
            said.extend(own.map(|file| tell("menu.sw.mfg_unlocker_version.own.note", &[&file])));
            said.extend(aside.then(|| tell("menu.sw.mfg_unlocker_version.own.streamline", &[unlocker::STREAMLINE_SWITCH])));
        }
        Item::Switch(at) if SWITCHES[usize::from(at)].key == "fsr_version" => said.extend(fsr4_advice(&fsr::fsr4())),
        Item::Switch(at) if SWITCHES[usize::from(at)].key == "truekeys" => {
            said.extend(truekeys::silent().then(|| tr("menu.sw.truekeys.silent")));
        }
        Item::Switch(at) if SWITCHES[usize::from(at)].key == FOR_RECONSTRUCTION && super::waits(s, item) == Timing::None => {
            said.extend(raw_rays(beer::standing(), super::reason(s, item).is_none()).map(tr));
        }
        Item::Switch(at) if SWITCHES[usize::from(at)].key == GRAIN_FILTER => {
            let on = super::launch(s).switches[usize::from(at)] != 0;
            said.extend(grain_filter(beer::standing(), on).map(tr));
        }
        Item::Switch(at) if SWITCHES[usize::from(at)].key == EXTRA_IMAGE && super::reason(s, item).is_none() => {
            said.extend(stopped_here(extra_image_word(s, usize::from(at))).map(|(key, named)| naming(key, named)));
        }
        _ => {}
    }
    said
}

pub(in crate::settings::menu) fn line(item: Item) -> Option<String> {
    if item == Item::SoundDevice { audio_start::line(tell) } else { None }
}

fn ceiling(s: &State, i: usize) -> Option<String> {
    let o = &s.opts[i];
    let asked = wanted(s, i).and_then(|k| o.def.choices.get(k)).map(|c| c.value);
    let held = retail_caps::in_effect(o.def.key, asked, o.title)?;
    let k = o.def.choices.iter().position(|c| (c.value - held).abs() < 1e-6)?;
    Some(tell("menu.held_at", &[&choices::name(s, i, Entry::Choice(k))]))
}

fn over_the_screen(s: &State, i: usize) -> Option<String> {
    let o = &s.opts[i];
    let asked = wanted(s, i).and_then(|k| o.def.choices.get(k)).map(|c| c.value).or(o.title)?;
    over(asked, hdr::known_peak()?).map(|peak| tell("menu.hdr_title.over", &[&choices::nits(peak)]))
}

fn over(asked: f64, peak: u32) -> Option<f64> {
    (asked > f64::from(peak)).then(|| f64::from(peak))
}

fn upscaler(s: &State, said: &mut Vec<String>) {
    if let Some(replaced) = dlss::title_aa_in_place_of() {
        said.push(title_aa(replaced));
        return;
    }
    let Some(now) = dlss::standing() else { return };
    let makes_fsr4_ready = matches!(&now.answers, Some((dlss::FSR, _))) && fsr::makes_fsr4_ready();
    if now.waits == Some(true) || makes_fsr4_ready {
        said.push(tr("upscaler.status.waits"));
    }
    let Some((upscaler, version)) = &now.answers else { return };
    let served = (*upscaler == dlss::FSR).then(fsr::served).flatten();
    let base = match *upscaler {
        dlss::DLSS => "DLSS".to_owned(),
        dlss::XESS => "XeSS".to_owned(),
        _ if served.as_ref().is_some_and(|s| s.light) => format!("{},", tr("menu.sw.fsr_version.4-light")),
        _ => "FSR".to_owned(),
    };
    let mut name = version.as_ref().map_or_else(|| base.clone(), |v| format!("{base} {v}"));
    if let Some(served) = served {
        let from = tr(if served.from_driver { "upscaler.status.driver" } else { "upscaler.status.package" });
        name = format!("{name} ({from})");
    }
    let key = if now.for_console {
        "upscaler.status.for_console"
    } else if now.for_frame_generation {
        "upscaler.status.for_fg"
    } else {
        "upscaler.status.answers"
    };
    said.push(tell(key, &[&name]));
    if *upscaler == dlss::FSR {
        let auto = crate::settings::switches::of("fsr_version").is_some_and(|at| super::launch(s).switches[at] == 0);
        said.extend(fsr4(&fsr::fsr4(), offer::tier() == Tier::Amd, auto));
    }
}

fn extra_image_word(s: &State, at: usize) -> &'static str {
    SWITCHES[at].words[usize::from(super::launch(s).switches[at])]
}

fn naming(key: &str, named: Option<Named>) -> String {
    named.map_or_else(|| tr(key), |named| tell(key, &[&named.said(tr)]))
}

fn stopped_here(word: &str) -> Option<(&'static str, Option<Named>)> {
    let ready = !card::extra_image_waits();
    let why = match ready {
        true if card::preview() => middle_image::stopped(),
        true => middle_image::why_none(),
        false => middle_image::kept_out(),
    };
    let lost_twice = middle_image::left_out_after_losses();
    why.filter(|_| word == "auto" || word == "on" && (ready || lost_twice)).map(|by| (kept_away(by, ready, lost_twice), named(by)))
}

pub(in crate::settings::menu) fn extra_image(s: &State) -> ExtraImage {
    let Some(at) = switches::of(EXTRA_IMAGE) else { return ExtraImage::Off };
    let item = Item::Switch(at as u8);
    let forced = choices::switch_forced(at).is_some();
    let word = if forced { "on" } else { extra_image_word(s, at) };
    if word == "off" || forced && card::extra_image_waits() {
        return ExtraImage::Off;
    }
    if let Some((why, named)) = visible::apart(s, item).map(|why| (why, None)).or_else(|| stopped_here(word)) {
        return ExtraImage::Stopped(why, named);
    }
    match card::extra_image_waits() {
        true if super::waits(s, item) == Timing::Launch => ExtraImage::Stopped("menu.when.launch", None),
        true => ExtraImage::Off,
        false => ExtraImage::Open,
    }
}

fn named(by: Stopped) -> Option<Named> {
    match by {
        Stopped::ScreenTooSlow(hz) => Some(Named::Number(hz)),
        Stopped::HeldAtStart(by) => Some(Named::Row(row_of(by))),
        _ => None,
    }
}

fn row_of(by: GivesWay) -> &'static str {
    match by {
        GivesWay::Upscaler => "panel.upscaler",
        GivesWay::Neural => "menu.sw.dlss_nr",
        GivesWay::Reconstruction => "menu.dlss_rr",
        GivesWay::Regeneration => "menu.fsr_rr",
        GivesWay::FrameWarp => "menu.frame_warp",
        GivesWay::Generation => "panel.frame_generation",
    }
}

fn kept_away(by: Stopped, ready: bool, lost_twice: bool) -> &'static str {
    match by {
        Stopped::CardLost if lost_twice => "menu.sw.middle_image.why.lost",
        Stopped::CardLost => "menu.sw.middle_image.state.after_loss",
        Stopped::NextStart => "menu.sw.middle_image.state.next_start",
        Stopped::HeldAtStart(_) => "menu.sw.middle_image.state.held_at_start",
        Stopped::OtherCardsScreen => "menu.sw.middle_image.state.screen",
        Stopped::QueueLimited => "menu.sw.middle_image.state.queue",
        Stopped::RaysNotTried => "menu.sw.middle_image.state.rays",
        Stopped::RaysNeedMemory => "menu.sw.middle_image.state.rays_memory",
        Stopped::SurfacesShared => "menu.sw.middle_image.state.shared",
        Stopped::SettingsFillTheCard => "menu.sw.middle_image.state.settings",
        Stopped::CardShort if ready => "menu.sw.middle_image.state.card",
        Stopped::CardShort => "menu.sw.middle_image.state.memory",
        Stopped::TooFewSteps => "menu.sw.middle_image.state.steps",
        Stopped::ScreenFed => "menu.sw.middle_image.state.screen_fed",
        Stopped::LimitFed => "menu.sw.middle_image.state.limit_fed",
        Stopped::LimitTooLow => "menu.sw.middle_image.state.limit_low",
        Stopped::LimitTooLowAlone => "menu.sw.middle_image.state.limit_low_alone",
        Stopped::NoneDrawn => "menu.sw.middle_image.state.none_drawn",
        Stopped::NotTakenByWindows => "menu.sw.middle_image.state.windows",
        Stopped::NotTakenByTheCard => "menu.sw.middle_image.state.not_taken",
        Stopped::CardLate => "menu.sw.middle_image.state.card_late",
        Stopped::NoRoom => "menu.sw.middle_image.state.room",
        Stopped::GenerationHeld => "menu.sw.middle_image.state.generation_held",
        Stopped::BesideGeneration => "menu.sw.middle_image.state.generation",
        Stopped::WhileInTheSettings => "menu.sw.middle_image.state.settings_open",
        Stopped::BesideNeural => "menu.sw.middle_image.state.neural",
        Stopped::BesideFrameWarp => "fg.why.frame_warp",
        Stopped::Later => "menu.sw.middle_image.state.later",
        Stopped::ScreenTooSlow(_) => "menu.sw.middle_image.state.vsync",
        Stopped::Unseen => "menu.sw.middle_image.state.unseen",
        Stopped::VirtualScreen => "menu.sw.middle_image.state.virtual_screen",
        Stopped::NoWorld => "menu.sw.middle_image.state.no_world",
        Stopped::Upscaled => "menu.sw.middle_image.why.upscaler",
        Stopped::UpscaledOnce => "menu.sw.middle_image.state.upscaler_once",
        Stopped::Fsr4 => "menu.sw.middle_image.why.fsr4",
    }
}

fn without_dlss(s: &State, i: usize) -> Option<String> {
    if super::reason(s, Item::Setting(i)).is_some() {
        return None;
    }
    let dlss = s.opts[i].def.choices.iter().position(|c| c.text == "dlss")?;
    dlss_absent(card::tier()?, super::locks::setting_choice(s, i, dlss))
}

fn dlss_absent(card: Tier, why: Option<String>) -> Option<String> {
    let rtx = matches!(card, Tier::Rtx50 | Tier::Rtx40 | Tier::Rtx30 | Tier::Rtx20);
    why.filter(|_| rtx).map(|why| tell("fg.why.generator", &["DLSS", &why]))
}

fn fsr4(fsr4: &Fsr4, amd: bool, auto: bool) -> Option<String> {
    let served = format!("FSR {}", fsr4.served.as_ref()?);
    if fsr4.reason_id == Some(FSR4_REFUSED) {
        return Some(tell("upscaler.status.fsr4_refused", &[&served]));
    }
    if fsr4.reason_id == Some(FSR4_NOT_OFFERED) {
        return amd.then(|| tell("upscaler.status.fsr4_not_offered", &[&served]));
    }
    (amd && auto && fsr4.left_to_choose())
        .then(|| tell("upscaler.status.fsr4_to_choose", &[&tr("menu.sw.fsr_version")]))
}

fn fsr4_advice(fsr4: &Fsr4) -> Option<String> {
    match fsr4.advised {
        Some(word) => Some(tell("menu.sw.fsr_version.advice", &[&tr(&format!("menu.sw.fsr_version.{word}"))])),
        None => fsr4.light.then(|| tr("menu.sw.fsr_version.untried")),
    }
}

pub(super) fn title_aa(replaced: u32) -> String {
    title_aa_for(replaced, console::current())
}

fn title_aa_for(replaced: u32, console: Console) -> String {
    if console == Console::SeriesS && replaced == dlss::DLSS {
        return format!("DLAA \u{2192} {} (Series S)", tr("panel.title_labels.3"));
    }
    if replaced == dlss::DLSS { tell("upscaler.status.title_aa", &["DLAA"]) } else { tr("upscaler.status.title_aa_native") }
}

fn advised_mode(s: &State, i: usize) -> Option<String> {
    let o = &s.opts[i];
    if wanted(s, i).is_some() || o.env.is_some() || !crate::settings::advised::mode_given() {
        return None;
    }
    Some(tell("menu.mode.advised", &[&choices::name(s, i, Entry::Choice(choices::own(o)?))]))
}

fn held() -> Option<String> {
    let ([w, h], most) = dlss::standing()?.held?;
    Some(tell("upscaler.status.held", &[&size_words([w as u32, h as u32]), &format!("{:.0}", most * 100.)]))
}

fn small_card(step: Option<u8>) -> Option<String> {
    let step = format!("{}/{}", step?, small_profile::most());
    Some(tell("texture.status.small_profile", &[&step]))
}

fn anti_lag() -> Vec<String> {
    if card::preview() || !antilag::reporting() {
        return Vec::new();
    }
    let now = antilag::state().filter(|state| !state.locked()).map(|now| tr(now.label()));
    let driver = antilag::driver_hold_ms().map(|ms| tell("menu.antilag.driver_holds", &[&ms.to_string()]));
    now.into_iter().chain(driver).collect()
}

fn neural_key(now: nr::Standing) -> Option<String> {
    match now {
        nr::Standing::NextStart => None,
        nr::Standing::OldDriver => Some("fg.why.driver_too_old".to_owned()),
        _ => Some(format!("menu.sw.dlss_nr.state.{}", now.word())),
    }
}

fn neural_lasts(now: nr::Standing, switching: bool) -> bool {
    match now {
        nr::Standing::NoUpscaler => !switching,
        nr::Standing::Ended
        | nr::Standing::NoRuntime
        | nr::Standing::Unsigned
        | nr::Standing::OtherFile
        | nr::Standing::OldDriver
        | nr::Standing::NotForDriver => true,
        nr::Standing::Off
        | nr::Standing::Active
        | nr::Standing::Paused
        | nr::Standing::Shared
        | nr::Standing::Slowed
        | nr::Standing::NoRoom
        | nr::Standing::NotRead
        | nr::Standing::NoGuides
        | nr::Standing::Preparing
        | nr::Standing::NextStart => false,
    }
}

pub(in crate::settings::menu) fn neural_kept_off(now: nr::Standing) -> Option<String> {
    let switching = dlss::standing().is_some_and(|upscaler| upscaler.waits == Some(true));
    neural_key(now).filter(|_| neural_lasts(now, switching)).map(|key| tr(&key))
}

fn lighter(now: &int8::State) -> Option<&'static str> {
    match now {
        int8::State::NothingToLighten => Some("menu.sw.dlss_int8.unused"),
        int8::State::SetAside => Some("menu.sw.dlss_int8.stopped"),
        int8::State::Refused(_) => Some("menu.sw.dlss_int8.refused"),
        int8::State::NotOffered
        | int8::State::Off
        | int8::State::NextStart
        | int8::State::Preparing
        | int8::State::On => None,
    }
}

fn raw_rays(now: beer::Standing, free: bool) -> Option<&'static str> {
    match now {
        beer::Standing::Draws => Some("menu.dlss_rr.running"),
        beer::Standing::Refused => Some("menu.sw.dlss_nr.state.ended"),
        beer::Standing::NotInThisRun => free.then_some("menu.sw.rr_reflections.not_this_run"),
        beer::Standing::NotAsked | beer::Standing::Rests => None,
    }
}

fn grain_filter(now: beer::Standing, on: bool) -> Option<&'static str> {
    let acts = matches!(now, beer::Standing::Draws | beer::Standing::Rests);
    (on && !acts).then_some("menu.sw.rr_grain_filter.unused")
}

fn neural(said: &mut Vec<String>) {
    let now = nr::standing();
    let report = nr::report();
    if now == nr::Standing::Off {
        return;
    }
    if now != nr::Standing::Active {
        said.extend(match report.missing_mb {
            Some(mb) => Some(tell("menu.sw.dlss_nr.state.no_room_by", &[&card::size(mb)])),
            None => neural_key(now).map(|key| tr(&key)),
        });
        return;
    }
    let part = |scale: f32| format!("{:.0}", scale * 100.);
    let chosen = nr::choices().scale;
    said.push(if report.automatic && report.scale < chosen {
        tell("menu.sw.dlss_nr.state.lowered", &[&part(report.scale), &part(chosen)])
    } else {
        tell("menu.sw.dlss_nr.state.active", &[&part(report.scale)])
    });
    said.extend(report.gpu_ms.map(|ms| tell("menu.sw.dlss_nr.state.cost", &[&number(&format!("{ms:.1}"))])));
}

fn budget() -> Option<String> {
    let mib = if *card_budget::limits::WIDE {
        card_budget::limits::applied_mib().map(|(budget, _)| budget)
    } else {
        adapter::budget_details().map(|(budget, _)| budget)
    }?;
    Some(tell("panel.budget_now", &[&card::size(mib)]))
}

fn rate(fps: f64) -> String {
    let tenths = (fps * 10.).round() / 10.;
    number(&if tenths.fract().abs() < 1e-6 { format!("{tenths:.0}") } else { format!("{tenths:.1}") })
}

fn rates(s: &State, i: usize) -> Option<String> {
    let o = &s.opts[i];
    let limit = o.written().filter(|v| (1.0..1000.).contains(v))?;
    series(limit, frame::pictures_now(), frame::displayed_cap_enabled() && o.env.is_none())
}

fn series(limit: f64, pictures: u32, displayed: bool) -> Option<String> {
    if pictures < 2 {
        return None;
    }
    let n = f64::from(pictures);
    let (shown, rendered) = if displayed { (limit, limit / n) } else { (limit * n, limit) };
    Some(tell("menu.cap_frames.series", &[&rate(shown), &rate(rendered), &pictures.to_string()]))
}

fn suspended(reason: Option<automatic::Reason>, base: Option<f64>) -> String {
    let why = match reason {
        Some(automatic::Reason::VramShort) => tr("panel.fg_suspended.vram"),
        _ => tell("panel.fg_suspended.low_base", &[&format!("{:.0}", automatic::SUSPEND_UNDER_FPS)]),
    };
    let now = base.map_or_else(String::new, |fps| format!(" ({})", choices::fps(&rate(fps))));
    lang::current().named(&tr("panel.fg_suspended"), &format!("{why}{now}"))
}

fn generation(s: &State, i: usize, said: &mut Vec<String>) {
    if card::generation_paused() {
        return said.push(tr("menu.fg_lost"));
    }
    let o = &s.opts[i];
    let now = automatic::report();
    if now.state == automatic::State::Suspended {
        said.push(suspended(now.reason, now.base_fps));
    }
    said.extend(dlssfg::applied().map(|applied| applied_words(&applied)));
    if let Some(reasons) = warnings(o, wanted(s, i)) {
        said.push(tell("fg.warning.because", &[&reasons.join(", ")]));
    }
    if unlocker::lifts(dlssfg::ngx_most().max(1)) {
        said.push(sentences(&[tr("fg.unlocker") + lang::current().stop(), tr("fg.unlocker_hint")]));
    }
    let route = fg_reason::route_run_text();
    said.extend(route.or_else(|| option(s, "frame_generator").and_then(|i| without_dlss(s, i))));
    let picked = wanted(s, i).and_then(|k| o.def.choices.get(k)).is_some_and(|c| c.value > 0.);
    if picked && dlss::own_asked() && (dlss::for_frame_generation() || dlss::asks_for_frame_generation() || dlss::native_at_start()) {
        let name = match dlss::automatic_now() {
            Some("fsr") => "FSR",
            Some("xess") => "XeSS",
            _ => "DLSS",
        };
        said.push(tell("fg.native_quality", &[name]));
    }
    said.extend((picked && card::amd_driver_can_pace()).then(|| tell("fg.amd_driver_paces", &[&tr("menu.tearing")])));
}

fn applied_words(a: &dlssfg::Applied) -> String {
    let name = a.generator.name();
    let mut said = vec![tell("fg.truth.applied", &[&format!("\u{d7}{}", a.set + 1)])];
    said.extend(a.confirmed.map(|seen| tell("fg.truth.confirmed", &[&number(&format!("{seen:.1}"))])));
    match shortfall(a) {
        Some(Shortfall::Refused) => {
            said.push(tell("fg.truth.refused", &[name, &format!("\u{d7}{}", a.asked.min(a.most) + 1)]));
        }
        Some(Shortfall::Shared) => said.push(tell("fg.truth.shared", &[&format!("\u{d7}{}", a.asked.min(a.most) + 1)])),
        Some(Shortfall::Fewer) => said.push(tell("fg.truth.fewer", &[name])),
        None => {}
    }
    sentences(&said)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shortfall {
    Refused,
    Shared,
    Fewer,
}

fn shortfall(a: &dlssfg::Applied) -> Option<Shortfall> {
    if a.set < a.asked.min(a.most) {
        return Some(if a.fewer { Shortfall::Shared } else { Shortfall::Refused });
    }
    a.confirmed.filter(|&c| c + 0.5 < a.set as f32).map(|_| Shortfall::Fewer)
}

fn warnings(o: &Opt, wanted: Option<usize>) -> Option<Vec<String>> {
    let m = Multiplier::of_generated(o.def.choices.get(wanted?)?.value as u32)?;
    let (generator, _) = dlssfg::offered().ok()?;
    let found = offer::warnings(generator, m);
    let base = offer::base_rate().and_then(|b| b.judged()).map_or_else(String::new, |fps| format!("{fps:.0}"));
    let words = |w: offer::Warning| match w {
        offer::Warning::LowBaseRate => tell("fg.warning.low_base", &[&base]),
        offer::Warning::CardTier => tr("fg.warning.tier"),
        offer::Warning::VideoMemory => tr("fg.warning.vram"),
    };
    (!found.is_empty()).then(|| found.into_iter().map(words).collect())
}

fn screen(space: Option<display::OutputSpace>, screen: hdr::ScreenHdr, refused: bool, said: &mut Vec<String>) {
    said.extend(space.map(|space| tell("menu.hdr.output", &[space.word()])));
    if refused {
        said.push(tr("menu.hdr.refused"));
    }
    said.extend(match screen {
        hdr::ScreenHdr::On(peak) => Some(tell("menu.hdr.windows_on", &[&format!("{:.0}", peak.max(0.))])),
        hdr::ScreenHdr::Off => Some(tr("menu.hdr.windows_off")),
        hdr::ScreenHdr::Unable => Some(tr("menu.hdr.unable")),
        hdr::ScreenHdr::Unknown => None,
    });
}

fn rt_off_note(on: bool, running: Standing, note: Option<&str>) -> bool {
    note.map(str::trim) != Some("0")
        && (!on || matches!(running, Standing::OffBySettings | Standing::BelowTier11(_) | Standing::SetupFailed))
}

pub(super) fn reconstruction_key(reason: RrReason) -> Option<&'static str> {
    Some(match reason {
        RrReason::On | RrReason::Waiting | RrReason::OffByPlayer | RrReason::OffByEnv | RrReason::NotAsked => return None,
        RrReason::NoDlss => "menu.dlss_rr.why.no_dlss",
        RrReason::DriverOld => "menu.dlss_rr.why.driver_old",
        RrReason::ModelMissing => "menu.dlss_rr.why.model_missing",
        RrReason::NotAvailable => "menu.dlss_rr.why.not_available",
        RrReason::UpscalerNotDlss => "menu.dlss_rr.why.upscaler_not_dlss",
        RrReason::RtOff => "menu.dlss_rr.why.rt_off",
        RrReason::NotHdr => "menu.dlss_rr.why.not_hdr",
        RrReason::CardMemory => "menu.dlss_rr.why.card_memory",
        RrReason::NoCamera => "menu.dlss_rr.why.no_camera",
        RrReason::GuidesMissing => "menu.dlss_rr.why.guides_missing",
        RrReason::AskedAgain => "menu.dlss_rr.why.asked_again",
        RrReason::GuidesFailed | RrReason::CreateFailed | RrReason::EvaluateFailed => "menu.dlss_rr.why.failed",
    })
}

fn reconstruction(s: &State) -> Option<String> {
    if regeneration::provider().is_some() {
        let key = match regeneration::kept_out() {
            _ if super::launch(s).rt_off => "menu.dlss_rr.why.rt_off",
            Some(KeptOut::UntilNextStart) => "menu.fsr_rr.next_start",
            Some(KeptOut::SharedMemory) => "menu.fsr_rr.shared",
            Some(KeptOut::SmallCard) => "menu.fsr_rr.small_card",
            None if regeneration::running() => "menu.fsr_rr.running",
            None => "menu.fsr_rr.inactive",
        };
        return regeneration::asked().then(|| tr(key));
    }
    if !visible(s, Item::DlssRr) || super::launch(s).rt_off {
        return None;
    }
    let now = rr::report();
    if now.running {
        return Some(tr("menu.dlss_rr.running"));
    }
    matches!(now.reason, RrReason::NoCamera | RrReason::GuidesMissing | RrReason::AskedAgain)
        .then(|| reconstruction_key(now.reason).map(tr))
        .flatten()
}

fn pad_words(status: PadStatus) -> String {
    let mut words = vec![status.name];
    words.extend(status.link.map(|link| {
        tr(match link {
            Link::Usb => "menu.pad.usb",
            Link::Bluetooth => "menu.pad.bluetooth",
            Link::Wireless => "menu.pad.wireless",
        })
    }));
    words.extend(status.charge.map(|charge| match charge {
        Charge::Wired => tr("menu.pad.wired"),
        Charge::Percent(p, charging) => tell(if charging { "menu.pad.charging" } else { "menu.pad.battery" }, &[&p.to_string()]),
        Charge::Level(level) => tr(&format!("menu.pad.battery_level.{level}")),
    }));
    words.join(", ")
}

fn shape(s: &State, shape: Shape) -> String {
    let series_s = console::current() == Console::SeriesS;
    let (size, pool) = match display::output_of(&display::next(), shape) {
        Output::Wide { stage, scene } => {
            let layout = match display::next_wide_ui() {
                WideUi::Centred if !display::taller(stage) => coroq_game::output::plan_centred_pool(stage, scene),
                _ => coroq_game::output::plan_wide_pool(stage, scene),
            };
            (layout.output, layout.pool)
        }
        Output::Listed(bounds) => {
            let size = coroq_game::output::listed_inside(bounds);
            (size, coroq_game::output::size_pool(coroq_game::output::legacy_ui(series_s, size), size))
        }
        Output::Default => {
            let size = chosen_output(s).unwrap_or_else(|| output_unchosen(series_s, display::next_monitor()));
            let stock = || coroq_game::output::stock(series_s).pool;
            (size, coroq_game::output::plan_ui_pool(series_s, size).map_or_else(stock, |l| l.pool))
        }
    };
    let (w, h) = dlss::render_size_asked(size[0] as i32, size[1] as i32);
    tell("menu.shape.status", &[&size_words([w as u32, h as u32]), &(pool >> 20).to_string()])
}

fn chosen_output(s: &State) -> Option<[u32; 2]> {
    let i = option(s, "resolution")?;
    let (w, h) = coroq_game::settings::unpack_size(s.opts[i].def.choices.get(wanted(s, i)?)?.value);
    Some([w, h])
}

pub(in crate::settings::menu) struct Part {
    pub name: String,
    pub value: String,
    pub picked: bool,
}

pub(in crate::settings::menu) fn parts(s: &State, item: Item) -> Vec<Part> {
    match item {
        Item::Together(at) => words::members(s, at).into_iter().map(|(name, value)| Part { name, value, picked: false }).collect(),
        Item::Setting(i) if s.opts[i].def.target == Target::UpscalerScale || s.opts[i].def.key == "scaling_mode" => {
            let now = choices::choices(s, item).and_then(|c| c.now);
            let all = choices::offered(s, i);
            let part = |(k, &entry): (usize, &Entry)| {
                let value = entry_size(s, i, entry)?;
                Some(Part { name: choices::name(s, i, entry), value, picked: Some(k) == now })
            };
            all.iter().enumerate().filter_map(part).collect()
        }
        _ => Vec::new(),
    }
}

fn entry_size(s: &State, i: usize, entry: Entry) -> Option<String> {
    let o = &s.opts[i];
    let (share, own) = match (entry, o.def.target) {
        (Entry::UltraQuality, _) => (0.77, None),
        (Entry::Choice(k), Target::UpscalerScale | Target::RenderScale) => (o.def.choices[k].value, None),
        (Entry::Choice(k), _) if o.def.key == "scaling_mode" => {
            let (a, b) = o.def.choices[k].text.split_once('/')?;
            let (a, b) = (a.parse::<u32>().ok()?, b.parse::<u32>().ok()?);
            (f64::from(a) / f64::from(b), Some((a, b)))
        }
        _ => return None,
    };
    if !(0.01..=1.).contains(&share) || super::locks::entry_reason(s, i, entry).is_some() {
        return None;
    }
    let size = match own.filter(|_| !dlss::in_the_titles_place()) {
        Some(ratio) => dlss::own_render_of(dlss::output_size(), ratio),
        None => render_size(share as f32),
    };
    (size[0] != 0).then(|| size_words(size))
}

pub(in crate::settings::menu) fn entry_note(s: &State, item: Item, k: usize) -> Option<String> {
    let Item::Setting(i) = item else { return None };
    entry_size(s, i, *choices::offered(s, i).get(k)?)
}

pub(in crate::settings::menu) fn beyond(s: &State, item: Item) -> Option<String> {
    let all = choices::choices(s, item)?;
    let scale = matches!(item, Item::Setting(i) if s.opts[i].def.target == Target::UpscalerScale);
    if !scale && !matches!(all.look, Look::Levels | Look::Steps) {
        return None;
    }
    let from = all.now? + 1;
    let why: Vec<Option<String>> = (from..all.names.len()).map(|k| super::choice_reason(s, item, k)).collect();
    why.iter().all(Option::is_some).then(|| why.into_iter().flatten().next()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(asked: u32, set: u32, most: u32, confirmed: Option<f32>) -> dlssfg::Applied {
        dlssfg::Applied { generator: dlssfg::Generator::Dlss, asked, set, most, fewer: false, confirmed }
    }

    #[test]
    fn a_shortfall_is_told_apart_from_a_card_that_takes_no_more() {
        assert_eq!(shortfall(&applied(3, 3, 3, Some(3.))), None);
        assert_eq!(shortfall(&applied(3, 1, 3, None)), Some(Shortfall::Refused));
        let shared = dlssfg::Applied { fewer: true, ..applied(5, 2, 5, None) };
        assert_eq!(shortfall(&shared), Some(Shortfall::Shared));
        let said = applied_words(&shared);
        assert!(["\u{d7}3", "\u{d7}6", "Indica Flow"].iter().all(|word| said.contains(word)), "{said}");
        assert_eq!(shortfall(&applied(5, 3, 3, None)), None);
        assert_eq!(shortfall(&applied(3, 3, 3, Some(1.2))), Some(Shortfall::Fewer));
    }

    #[test]
    fn a_limit_says_what_is_rendered_and_what_is_displayed() {
        assert_eq!(series(60., 1, true), None);
        let displayed = series(60., 2, true).unwrap();
        assert!(displayed.contains("60") && displayed.contains("30"), "{displayed}");
        let rendered = series(60., 2, false).unwrap();
        assert!(rendered.contains("120") && rendered.contains("60"), "{rendered}");
    }

    #[test]
    fn highlights_say_what_the_screen_shows_only_above_it() {
        assert_eq!(over(1000., 600), Some(600.));
        assert_eq!(over(600., 600), None);
        assert_eq!(over(400., 1000), None);
    }

    #[test]
    fn an_rtx_card_says_why_dlss_is_missing_and_only_then() {
        let old = tr("fg.why.driver_too_old");
        for card in [Tier::Rtx20, Tier::Rtx30, Tier::Rtx40, Tier::Rtx50] {
            let said = dlss_absent(card, Some(old.clone())).unwrap();
            assert!(said.starts_with("DLSS") && said.ends_with(&old), "{said}");
            assert_eq!(dlss_absent(card, None), None);
        }
        for card in [Tier::OtherNvidia, Tier::Amd, Tier::Intel, Tier::Unknown] {
            assert_eq!(dlss_absent(card, Some(old.clone())), None);
        }
    }

    #[test]
    fn a_ray_for_every_point_says_whether_it_draws_and_what_it_waits_for() {
        use crate::settings::{lang::Lang, locale};
        use beer::Standing::{Draws, NotAsked, NotInThisRun, Refused, Rests};
        assert_eq!([NotAsked, Rests].map(|now| raw_rays(now, true)), [None; 2], "the row of Ray Reconstruction says why");
        assert_eq!(raw_rays(NotInThisRun, false), None, "the row already says what it needs");
        let said = [Draws, NotInThisRun, Refused].map(|now| raw_rays(now, true).unwrap());
        for lang in Lang::ALL {
            for key in said {
                assert!(locale::get(lang, key).is_some_and(|said| !said.is_empty()), "{key} in {}", lang.code());
            }
        }
    }

    #[test]
    fn the_grain_filter_says_that_it_does_nothing_while_no_ray_for_every_point_is_drawn() {
        use crate::settings::{lang::Lang, locale};
        use beer::Standing::{Draws, NotAsked, NotInThisRun, Refused, Rests};
        assert_eq!([Draws, Rests].map(|now| grain_filter(now, true)), [None; 2]);
        for now in [NotAsked, NotInThisRun, Refused] {
            assert_eq!(grain_filter(now, false), None, "{now:?}: turned off, it has nothing to say");
            let key = grain_filter(now, true).unwrap();
            for lang in Lang::ALL {
                let sharp = locale::text(lang, "menu.sw.rr_reflections.sharp");
                assert!(locale::get(lang, key).is_some_and(|said| said.contains(sharp)), "{key} in {}", lang.code());
            }
        }
    }

    #[test]
    fn the_lighter_dlss_says_why_it_does_nothing_in_every_language() {
        use crate::settings::{lang::Lang, locale};
        use int8::State::*;
        for now in [NotOffered, Off, NextStart, Preparing, On] {
            assert_eq!(lighter(&now), None, "{now:?}");
        }
        for now in [NothingToLighten, SetAside, Refused("the driver".to_owned())] {
            let key = lighter(&now).unwrap();
            for lang in Lang::ALL {
                assert!(locale::get(lang, key).is_some_and(|said| !said.is_empty()), "{key} in {}", lang.code());
            }
        }
    }

    #[test]
    fn dlss_5_says_where_it_stands_in_every_language() {
        use crate::settings::{lang::Lang, locale};
        use nr::Standing::*;
        let states = [
            Active, Ended, NoUpscaler, Paused, Shared, Slowed, NoRoom, NotRead, NoGuides, Preparing, NoRuntime, Unsigned,
            OtherFile, OldDriver, NotForDriver,
        ];
        assert_eq!(neural_key(NextStart), None, "when it applies says it");
        let keys = states.into_iter().map(|now| neural_key(now).unwrap()).chain(["menu.sw.dlss_nr.rtx40".to_owned()]);
        for key in keys {
            for lang in Lang::ALL {
                assert!(locale::get(lang, &key).is_some_and(|said| !said.is_empty()), "{key} in {}", lang.code());
            }
        }
    }

    #[test]
    fn the_key_of_dlss_5_gives_only_the_reasons_that_last() {
        use nr::Standing::*;
        for now in [NoUpscaler, Ended, NoRuntime, Unsigned, OtherFile, OldDriver, NotForDriver] {
            assert!(neural_lasts(now, false), "{now:?}");
            assert_eq!(neural_kept_off(now), neural_key(now).map(|key| tr(&key)), "{now:?}");
        }
        for now in [Off, Active, Paused, Shared, Slowed, NoRoom, NotRead, NoGuides, Preparing, NextStart] {
            assert_eq!(neural_kept_off(now), None, "{now:?} may pass by itself just after a press");
        }
        assert!(!neural_lasts(NoUpscaler, true), "an upscaler is about to take over");
        assert!(neural_lasts(NoRuntime, true));
    }

    #[test]
    fn a_small_card_says_its_step_and_only_then() {
        assert_eq!(small_card(None), None);
        assert!(small_card(Some(1)).is_some_and(|said| said.contains("1/") && !said.contains(['{', '}'])));
    }

    #[test]
    fn interiors_lose_their_light_only_when_rays_are_off() {
        assert!(rt_off_note(false, Standing::On, None));
        assert!(!rt_off_note(true, Standing::On, None));
        assert!(rt_off_note(true, Standing::SetupFailed, None));
        assert!(!rt_off_note(false, Standing::On, Some("0")));
    }

    #[test]
    fn all_that_keeps_the_extra_image_away_is_said_in_every_language() {
        use crate::settings::{lang::Lang, locale};
        use Stopped::*;
        let all = [
            NextStart, CardLost, OtherCardsScreen, QueueLimited, RaysNotTried, RaysNeedMemory, SurfacesShared, SettingsFillTheCard, CardShort,
            TooFewSteps, ScreenFed, NoneDrawn, NotTakenByWindows, NotTakenByTheCard, CardLate, NoRoom, GenerationHeld, BesideGeneration,
            WhileInTheSettings, BesideNeural, BesideFrameWarp, Later, Fsr4, LimitFed, ScreenTooSlow(58), Unseen, VirtualScreen, NoWorld, Upscaled,
            HeldAtStart(GivesWay::Neural), LimitTooLow, LimitTooLowAlone, UpscaledOnce,
        ];
        let mut keys = Vec::new();
        for (ready, lost_twice) in [(true, false), (false, false), (false, true)] {
            keys.extend(all.map(|by| kept_away(by, ready, lost_twice)));
        }
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), all.len() + 2, "a start with too little memory, one lost card and two");
        use GivesWay::*;
        keys.extend([Upscaler, Neural, Reconstruction, Regeneration, FrameWarp, Generation].map(row_of));
        for key in keys {
            for lang in Lang::ALL {
                assert!(locale::get(lang, key).is_some_and(|said| !said.is_empty()), "{key} in {}", lang.code());
            }
        }
    }

    #[test]
    fn a_radeon_says_that_fsr_4_is_missing_or_left_to_choose() {
        let missing = Fsr4 { offered: false, light: false, reason_id: Some(FSR4_NOT_OFFERED), ..available("3.1.5") };
        assert!(fsr4(&missing, true, true).is_some_and(|said| said.contains("FSR 3.1.5")));
        assert_eq!(fsr4(&missing, false, true), None);
        assert!(fsr4(&available("3.1.6"), true, true).is_some_and(|said| said.contains(&tr("menu.sw.fsr_version"))));
        assert_eq!(fsr4(&available("3.1.6"), true, false), None, "a version was chosen");
        assert_eq!(fsr4(&available("3.1.6"), false, true), None);
        assert_eq!(fsr4(&available("4.1.2"), true, true), None);
    }

    fn available(served: &str) -> Fsr4 {
        Fsr4 { offered: true, light: true, advised: None, served: Some(served.into()), reason_id: None }
    }

    #[test]
    fn a_refusal_of_the_driver_is_said_on_any_card() {
        let refused = Fsr4 { offered: false, light: false, reason_id: Some(FSR4_REFUSED), ..available("3.1.6") };
        for (amd, auto) in [(true, false), (true, true), (false, false)] {
            assert!(fsr4(&refused, amd, auto).is_some_and(|said| said.contains("FSR 3.1.6") && said.contains("FSR 4")));
        }
        assert_eq!(fsr4_advice(&refused), None);
    }

    #[test]
    fn the_version_to_choose_is_advised_where_amd_offers_it_and_only_tried_elsewhere() {
        for (word, named) in [("4", "FSR 4"), ("4-light", &tr("menu.sw.fsr_version.4-light"))] {
            let advice = fsr4_advice(&Fsr4 { advised: Some(word), ..available("3.1.6") }).expect("an advice");
            assert!(advice.contains(named) && advice.contains("26.10.1"), "{advice}");
        }
        assert_eq!(fsr4_advice(&available("3.1.6")), Some(tr("menu.sw.fsr_version.untried")));
        assert_eq!(fsr4_advice(&Fsr4 { offered: false, ..available("3.1.6") }), Some(tr("menu.sw.fsr_version.untried")), "GeForce, Arc");
        assert_eq!(fsr4_advice(&Fsr4 { light: false, ..available("4.1.2") }), None, "RX 9000");
    }
}
