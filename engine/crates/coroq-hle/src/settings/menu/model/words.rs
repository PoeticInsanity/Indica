// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use super::choices::choices;
use super::{ABOUT, Item, action_label, binding_help, card, input_rows, pad_label, placement, tell, tr};
use crate::body_shape::BODY;
use crate::settings::{Opt, State, addons, bindings, editor, lang, locale, padmap, profile, switches::SWITCHES};
use coroq_gpu::overlay::menu::Flag;
use coroq_gpu::presentation::{
    display::{Shape, WideUi},
    hdr,
    low_latency::Row,
    upscale::regeneration,
};

pub(super) fn shape_key(shape: Shape) -> &'static str {
    match shape {
        Shape::Own => "menu.shape.16_9",
        Shape::Screen => "menu.shape.screen",
        Shape::Tall => "menu.shape.16_10",
        Shape::Wide21 => "menu.shape.21_9",
        Shape::Wide32 => "menu.shape.32_9",
    }
}

pub(super) fn wide_ui_key(way: WideUi) -> &'static str {
    match way {
        WideUi::Edges => "menu.wide_ui.edges",
        WideUi::Centred => "menu.wide_ui.centered",
    }
}

pub(super) fn hdr_mode_key(mode: hdr::Mode) -> &'static str {
    match mode {
        hdr::Mode::Auto => "menu.hdr.auto",
        hdr::Mode::On => "on",
        hdr::Mode::Off => "off",
    }
}

const PICTURE: [&str; 9] = [
    "resolution",
    "frame_rate",
    "scaling_mode",
    "taa",
    "motion_blur",
    "motion_blur_limit",
    "motion_blur_scale",
    "gamma",
    "sync_interval",
];

fn own_words(o: &Opt, about: bool) -> String {
    let key = o.def.key;
    if about && key == "frame_rate" && !coroq_gpu::submission::frame::displayed_cap_enabled() {
        return tr("panel.help.base_rate");
    }
    let id = match PICTURE.iter().position(|k| *k == key) {
        Some(i) => format!("{}.{i}", if about { "panel.help.title" } else { "panel.title_labels" }),
        None => format!("title.{key}.{}", if about { "about" } else { "label" }),
    };
    if let Some(text) = locale::get(lang::current(), &id) {
        return text.into();
    }
    let row = || card::latency_row().unwrap_or(Row::Reflex);
    let (label, help) = match key {
        "upscaler" => ("panel.upscaler", "ui.help.upscaler"),
        "upscaler_mode" => ("ui.scale", "ui.help.scale"),
        "render_scale" => ("ui.render_scale", "ui.help.render_scale"),
        "upscaler_sharpening" => ("panel.sharpen", "ui.help.sharpen"),
        "frame_generation" => ("panel.frame_generation", generation_help(row())),
        "frame_generator" => ("ui.generator", "ui.help.generator"),
        "reflex" if card::latency_beside().is_some() => ("menu.latency", "menu.latency.help"),
        "reflex" => (row().label_key(), row().help_key()),
        "texture_detail" => ("ui.texture", "ui.help.texture"),
        _ => return if about { o.def.about } else { o.def.label }.into(),
    };
    tr(if about { help } else { label })
}

fn generation_help(row: Row) -> &'static str {
    if row == Row::Reflex { "ui.help.fg" } else { "ui.help.fg_other" }
}

pub(in crate::settings::menu) fn flag(s: &State, item: Item) -> Option<Flag> {
    if let Item::Fold(at) = item {
        return placement::table().groups[usize::from(at)]
            .support
            .then(|| Flag { word: tr("menu.flag.support"), strong: false });
    }
    let flag = placement::flag_of(item.id(s)?)?;
    Some(Flag { word: tr(&format!("menu.flag.{flag}")), strong: flag == "unofficial" })
}

fn without_flag(label: String) -> String {
    match label.rfind(['(', '\u{ff08}']) {
        Some(at) if at > 0 => label[..at].trim_end().to_owned(),
        _ => label,
    }
}

pub(in crate::settings::menu) fn label(s: &State, item: Item) -> String {
    if super::super::achievements::is_item(item) {
        return super::super::achievements::label(s, item);
    }
    let id = item.id(s);
    if let Some(key) = id.and_then(placement::label_of) {
        return tr(key);
    }
    let label = name(s, item);
    if id.and_then(placement::flag_of).is_some() { without_flag(label) } else { label }
}

fn name(s: &State, item: Item) -> String {
    let group = |at: u8| placement::table().groups[usize::from(at)].label.map_or_else(String::new, tr);
    let key = match item {
        Item::Title(at) | Item::Fold(at) => return group(at),
        Item::AchFilter | Item::AchTrophy | Item::AchEntry(_) | Item::AchInfo(_) => return String::new(),
        Item::Setting(i) => return own_words(&s.opts[i], false),
        Item::Together(_) => return String::new(),
        Item::Switch(at) => return tr(&format!("menu.sw.{}", SWITCHES[usize::from(at)].key)),
        Item::ScreenEffect(at) => return tr(&format!("menu.{}", editor::SCREEN_EFFECTS[usize::from(at)].0)),
        Item::Section(n) => return tr(&format!("panel.sections.{n}")),
        Item::Input(row) => return input_rows::label(row),
        Item::Bind(action) => return action_label(action),
        Item::PadButton(button) => return pad_label(button),
        Item::DlcAddon(at) => return tr(&format!("menu.dlc.{}", addons::FREE[usize::from(at)].name)),
        Item::About(at) => return tr(&format!("menu.about.{}", ABOUT[usize::from(at)])),
        Item::Body(at) => return tr(&format!("candybody.{}", BODY[usize::from(at)].key)),
        Item::Fx(at) => return tr(crate::candyfx::ROWS[usize::from(at)].id),
        Item::BodyWho => "candybody.who",
        Item::BodyReset => "candybody.reset",
        Item::DlssRr if regeneration::provider().is_some() => "menu.fsr_rr",
        Item::Picker => "preset.name",
        Item::Sharpening => "panel.sharpen",
        Item::Display => "panel.display",
        Item::Tearing => "menu.tearing",
        Item::Aspect => "panel.aspect",
        Item::Shape => "menu.shape",
        Item::WideUi => "menu.wide_ui",
        Item::Hdr => "menu.hdr",
        Item::ColorFilter => "menu.color_filter",
        Item::HdrLook => "menu.hdr_look",
        Item::HdrPeak => "menu.hdr_peak",
        Item::HdrPaper => "menu.hdr_paper_white",
        Item::HdrBlack => "menu.hdr_black",
        Item::Console => "panel.console",
        Item::DlssModel => "panel.dlss_preset",
        Item::Vram => "panel.limit",
        Item::AliasShare => "panel.alias_share",
        Item::TextureBudget => "panel.texture_budget",
        Item::Anisotropy => "menu.anisotropy",
        Item::TextureSharpness => "menu.texture_sharpness",
        Item::RayTracing => "menu.rt",
        Item::RtOffLight => "menu.rt_off_light",
        Item::FgAuto => "menu.fg_auto",
        Item::CapFrames => "menu.cap_frames",
        Item::DlssRr => "menu.dlss_rr",
        Item::AntiLag => "menu.antilag",
        Item::FrameWarp => "menu.frame_warp",
        Item::FrameWarpReach => "menu.frame_warp_reach",
        Item::FrameWarpEdges => "menu.frame_warp_edges",
        Item::DlssFgRoute => "menu.dlss_fg_route",
        Item::XefgMfg => "menu.xefg_mfg",
        Item::MfgUnlocker => "menu.mfg_unlocker",
        Item::BackgroundCap => "menu.background_cap",
        Item::Vrr => "menu.vrr_cap",
        Item::FirstPerson => "menu.first_person",
        Item::FirstPersonFov => "menu.first_person_fov",
        Item::FovOnFoot => "menu.fov_on_foot",
        Item::FovVehicle => "menu.fov_vehicle",
        Item::RainFix => "menu.rain_fix",
        Item::Priority => "menu.priority",
        Item::Cores => "menu.cores",
        Item::Ecores => "menu.ecores",
        Item::PipelineWorkers => "menu.pipeline_workers",
        Item::KeepAwake => "menu.keep_awake",
        Item::Perf => "ui.show_perf",
        Item::View => "panel.adv.view",
        Item::Corner => "panel.position",
        Item::LargeFigure => "panel.large_figure",
        Item::FlowShown => "panel.flow_shown",
        Item::SimpleClose => "panel.simple_close",
        Item::SimpleBackground => "panel.simple_background",
        Item::SimpleTopCenter => "panel.simple_top_center",
        Item::SimpleFps => "panel.simple_fps",
        Item::Opacity => "panel.opacity",
        Item::PanelScale => "panel.scale",
        Item::CycleKey => "panel.cycle_key",
        Item::Hotkey => "panel.key",
        Item::ShaderBadge => "panel.shader_badge",
        Item::Alerts => "panel.alerts",
        Item::PrepOverlay => "panel.prep_overlay",
        Item::BenchSize => "panel.bench_size",
        Item::BenchPlace => "panel.bench_position",
        Item::Measure => "menu.measure",
        Item::Limiter => "panel.limiter",
        Item::KeyLayout => "menu.keys.layout",
        Item::KeyContext => "menu.keys.context",
        Item::PadContext => "menu.pad.context",
        Item::NativeKbm => "menu.keys.native.enabled",
        Item::ResetKeys => "menu.keys.reset",
        Item::ResetPad => "menu.pad.reset",
        Item::IgnoreKbm => "menu.kbm",
        Item::MouseEnabled => "menu.mouse",
        Item::MouseSensitivity => "menu.mouse.sensitivity",
        Item::MouseInvert => "menu.mouse.invert",
        Item::WheelInvert => "menu.mouse.wheel_invert",
        Item::WheelZoom => "menu.mouse.wheel_zoom",
        Item::VehicleCamera => "menu.mouse.vehicle_camera",
        Item::PadMenu => "menu.pad.open",
        Item::Prompts => "menu.prompts",
        Item::PadTriggers => "menu.dualsense.triggers",
        Item::PadIntensity => "menu.dualsense.intensity",
        Item::PadLight => "menu.dualsense.light",
        Item::PadHaptics => "menu.dualsense.haptics",
        Item::PadVibration => "menu.dualsense.vibration",
        Item::SoundDevice => "audio.device",
        Item::SoundVolume => "audio.volume",
        Item::SoundMute => "audio.mute_unfocused",
        Item::SoundChannels => "audio.channels",
        Item::SoundLatency => "audio.latency",
        Item::Language => "menu.page.language",
        Item::Dlc => "menu.dlc.all",
        Item::Restart => "menu.restart",
    };
    tr(key)
}

pub(in crate::settings::menu) fn help(s: &State, item: Item) -> String {
    if super::super::achievements::is_item(item) {
        return super::super::achievements::help_text(s, item);
    }
    let key = match item {
        Item::Title(_) => return String::new(),
        Item::AchFilter | Item::AchTrophy | Item::AchEntry(_) | Item::AchInfo(_) => return String::new(),
        Item::Fold(at) => return tr(&format!("{}.help", placement::table().groups[usize::from(at)].label.unwrap_or_default())),
        Item::Picker => return super::super::presets::help(s),
        Item::Setting(i) => return own_words(&s.opts[i], true),
        Item::Together(at) => return tr(&format!("menu.row.{}.help", placement::table().together[usize::from(at)].name)),
        Item::Switch(_) if super::choices::own_file_alone(item) => "menu.sw.mfg_unlocker_version.built_in",
        Item::Switch(at) => return tr(&format!("menu.sw.{}.help", SWITCHES[usize::from(at)].key)),
        Item::ScreenEffect(at) => return tr(&format!("menu.{}.help", editor::SCREEN_EFFECTS[usize::from(at)].0)),
        Item::Input(row) => return input_rows::help(row),
        Item::Bind(action) => return binding_help::for_action(action, s.menu.key_context, &profile::current()),
        Item::PadButton(_) => "menu.pad.help",
        Item::DlssRr if regeneration::provider().is_some() => "menu.fsr_rr.help",
        Item::Sharpening => match super::word(s, "upscaler") {
            Some("dlss") => "menu.row.sharpening.dlss",
            Some("fsr") => "menu.row.sharpening.fsr",
            _ => "menu.row.sharpening.help",
        },
        Item::View if direct_close() => "panel.help.direct_cycle",
        Item::CycleKey if direct_close() => "panel.help.direct_cycle",
        Item::Display => "panel.help.display",
        Item::Tearing => "menu.tearing.help",
        Item::Aspect => "panel.help.aspect",
        Item::Shape => "menu.shape.help",
        Item::WideUi => "menu.wide_ui.help",
        Item::Hdr => "menu.hdr.help",
        Item::ColorFilter => "menu.color_filter.help",
        Item::HdrLook => "menu.hdr_look.help",
        Item::HdrPeak => "menu.hdr_peak.help",
        Item::HdrPaper => "menu.hdr_paper_white.help",
        Item::HdrBlack => "menu.hdr_black.help",
        Item::Console => "panel.help.console",
        Item::DlssModel => "panel.help.dlss_preset",
        Item::Vram => "panel.limit_help",
        Item::AliasShare => "panel.help.alias_share",
        Item::TextureBudget => "panel.help.texture_budget",
        Item::Anisotropy => "menu.anisotropy.help",
        Item::TextureSharpness => "menu.texture_sharpness.help",
        Item::RayTracing => "menu.rt.help",
        Item::RtOffLight => "menu.rt_off_light.help",
        Item::FgAuto => "menu.fg_auto.help",
        Item::CapFrames => "menu.cap_frames.help",
        Item::DlssRr => "menu.dlss_rr.help",
        Item::AntiLag => "menu.antilag.help",
        Item::FrameWarp => "menu.frame_warp.help",
        Item::FrameWarpReach => "menu.frame_warp_reach.help",
        Item::FrameWarpEdges => "menu.frame_warp_edges.help",
        Item::DlssFgRoute => "menu.dlss_fg_route.help",
        Item::XefgMfg => "menu.xefg_mfg.help",
        Item::MfgUnlocker => "menu.mfg_unlocker.help",
        Item::BackgroundCap => "menu.background_cap.help",
        Item::Vrr => "menu.vrr_cap.help",
        Item::FirstPerson => "menu.first_person.help",
        Item::FirstPersonFov => "menu.first_person_fov.help",
        Item::FovOnFoot => "menu.fov_on_foot.help",
        Item::FovVehicle => "menu.fov_vehicle.help",
        Item::RainFix => "menu.rain_fix.help",
        Item::Priority => "menu.priority.help",
        Item::Cores => "menu.cores.help",
        Item::Ecores => "menu.ecores.help",
        Item::PipelineWorkers => "menu.pipeline_workers.help",
        Item::KeepAwake => "menu.keep_awake.help",
        Item::Perf => return tell("panel.help.perf", &[&bindings::key_label(profile::current().cycle_key)]),
        Item::View => "panel.adv.help_view",
        Item::Corner => "panel.help.corner",
        Item::LargeFigure => "panel.help.large_figure",
        Item::FlowShown => "panel.help.flow_shown",
        Item::SimpleClose => "panel.help.simple_close",
        Item::SimpleBackground => "panel.help.simple_background",
        Item::SimpleTopCenter => "panel.help.simple_top_center",
        Item::SimpleFps => "panel.help.simple_fps",
        Item::Opacity => "panel.help.opacity",
        Item::PanelScale => "panel.help.scale",
        Item::Section(_) => "panel.help.sections",
        Item::CycleKey => "panel.help.cycle_key",
        Item::Hotkey => "panel.help.key",
        Item::ShaderBadge => "panel.help.shader_badge",
        Item::Alerts => "panel.help.alerts",
        Item::PrepOverlay => "panel.help.prep_overlay",
        Item::BenchSize => "panel.help.bench_size",
        Item::BenchPlace => "panel.help.bench_position",
        Item::Measure => "menu.measure.help",
        Item::Limiter => "panel.help.limiter",
        Item::KeyLayout if profile::current().base == bindings::Base::Unknown => "menu.keys.layout.unknown.help",
        Item::KeyLayout => "menu.keys.layout.help",
        Item::KeyContext => "menu.keys.context.help",
        Item::PadContext => "menu.pad.context.help",
        Item::NativeKbm => "menu.keys.native.help",
        Item::ResetKeys => "menu.keys.reset.help",
        Item::ResetPad if !padmap::contexts_on() => return String::new(),
        Item::ResetPad => "menu.pad.reset.help",
        Item::IgnoreKbm => "menu.kbm.help",
        Item::MouseEnabled => "menu.mouse.help",
        Item::MouseSensitivity => "menu.mouse.sensitivity.help",
        Item::MouseInvert => "menu.mouse.invert.help",
        Item::WheelInvert => "menu.mouse.wheel_invert.help",
        Item::WheelZoom => "menu.mouse.wheel_zoom.help",
        Item::VehicleCamera => "menu.mouse.vehicle_camera.help",
        Item::PadMenu => "menu.pad.open.help",
        Item::Prompts => "menu.prompts.help",
        Item::PadTriggers => "menu.dualsense.help",
        Item::PadIntensity => "menu.dualsense.intensity.help",
        Item::PadLight => "menu.dualsense.light.help",
        Item::PadHaptics => "menu.dualsense.haptics.help",
        Item::PadVibration => "menu.dualsense.vibration.help",
        Item::SoundDevice => "audio.device.help",
        Item::SoundVolume => "audio.volume.help",
        Item::SoundMute => "audio.mute_unfocused.help",
        Item::SoundChannels => "audio.channels.help",
        Item::SoundLatency => "audio.latency.help",
        Item::Language => "menu.language.help",
        Item::Dlc => "menu.dlc.help",
        Item::DlcAddon(_) => return String::new(),
        Item::Restart => "menu.restart.help",
        Item::About(at) => return tr(&format!("menu.about.{}.help", ABOUT[usize::from(at)])),
        Item::Body(at) => return tr(&format!("candybody.{}.help", BODY[usize::from(at)].key)),
        Item::Fx(at) => return tr(&format!("{}.help", crate::candyfx::ROWS[usize::from(at)].id)),
        Item::BodyWho => "candybody.who.help",
        Item::BodyReset => "candybody.reset.help",
    };
    tr(key)
}

fn direct_close() -> bool {
    let p = profile::current();
    p.simple_close && !p.advanced
}

pub(super) fn members(s: &State, at: u8) -> Vec<(String, String)> {
    let Some(level) = placement::table().together[usize::from(at)].levels.first() else { return Vec::new() };
    level
        .values
        .iter()
        .map(|&(i, _)| {
            let item = Item::Setting(i);
            (label(s, item), choices(s, item).map_or_else(String::new, |c| c.value().to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::lang::Lang;

    #[test]
    fn every_fold_says_what_it_holds_in_one_sentence() {
        for group in placement::table().groups.iter().filter(|group| group.fold && !group.rows.is_empty()) {
            let label = group.label.unwrap();
            for lang in Lang::ALL {
                let said = locale::get(lang, &format!("{label}.help")).unwrap_or_default();
                assert!(said.ends_with(['.', '\u{3002}']) && Some(said) != locale::get(lang, label), "{label} {lang:?}");
            }
        }
    }

    #[test]
    fn frame_generation_speaks_of_reflex_only_where_the_card_has_it() {
        assert_eq!(generation_help(Row::Reflex), "ui.help.fg");
        for row in [Row::AntiLag, Row::Xell] {
            for lang in Lang::ALL {
                let said = locale::get(lang, generation_help(row)).unwrap_or_default();
                assert!(said.contains("60 FPS") && !said.contains("Reflex"), "{row:?} {lang:?}: {said}");
            }
        }
    }

    #[test]
    fn the_sharpening_names_each_upscaler_whose_picture_it_takes() {
        for lang in Lang::ALL {
            for key in ["menu.row.sharpening.help", "ui.help.sharpen"] {
                let said = locale::get(lang, key).unwrap_or_default();
                assert!(["DLSS", "FSR", "XeSS"].iter().all(|name| said.contains(name)), "{key} {lang:?}: {said}");
            }
        }
    }

    #[test]
    fn a_tag_takes_the_place_of_the_words_in_brackets() {
        assert_eq!(without_flag("Frame Warp (experimental)".into()), "Frame Warp");
        assert_eq!(without_flag("帧扭曲（实验性）".into()), "帧扭曲");
        assert_eq!(without_flag("XeSS FG \u{d7}3".into()), "XeSS FG \u{d7}3");
    }
}
