// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::super::{
    Pick, State,
    bindings::{self, Action, Bindings},
    editor, lang, locale, padmap, profile,
    profile_text::{MenuOpen, OnFootSettings, VehicleCamera},
};
use super::placement;
use crate::modules::input::gameinput::{Family, last_family};
use coroq_gpu::presentation::upscale::regeneration;

mod binding_help;
pub(super) mod card;
pub(super) mod choices;
mod facts;
mod fg_reason;
pub(super) mod input_rows;
pub(super) mod locks;
mod mfg_driver;
pub(super) mod sharpening;
pub(super) mod sizes;
pub(super) mod timing;
mod visible;
mod words;

pub(in crate::settings) use card::auto_takes_xess;
pub(super) use choices::{Choices, Look, choices};
pub(super) use facts::{beyond, entry_note, extra_image, facts, line, neural_kept_off, parts};
pub(super) use locks::{choice_reason, fixed, reason};
pub(in crate::settings) use timing::acts_at_once;
pub(super) use timing::{timing, waits};
#[cfg(test)]
pub(super) use visible::KEPT_BACK;
pub(super) use visible::{dlss_chosen, hidden, hidden_by, kept_back, visible};
pub(super) use words::{flag, help, label};

pub(super) fn tr(key: &str) -> String {
    ASKED.with(|asked| {
        if let Some(keys) = asked.borrow_mut().as_mut() {
            keys.push(key.to_owned());
        }
    });
    locale::text(lang::current(), key).into()
}

pub(super) fn tell(key: &str, values: &[&str]) -> String {
    locale::format(&tr(key), values)
}

pub(super) fn sentences(said: &[String]) -> String {
    lang::current().sentences(said)
}

thread_local! {
    static ASKED: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn asked<T>(work: impl FnOnce() -> T) -> (T, Vec<String>) {
    let before = ASKED.with(|asked| asked.borrow_mut().replace(Vec::new()));
    let out = work();
    let keys = ASKED.with(|asked| std::mem::replace(&mut *asked.borrow_mut(), before)).unwrap_or_default();
    (out, keys)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Item {
    Title(u8),
    Fold(u8),
    Picker,
    Together(u8),
    Setting(usize),
    Sharpening,
    Display,
    Tearing,
    Aspect,
    Shape,
    WideUi,
    Hdr,
    ColorFilter,
    HdrLook,
    HdrPeak,
    HdrPaper,
    HdrBlack,
    Console,
    DlssModel,
    Vram,
    AliasShare,
    TextureBudget,
    Anisotropy,
    TextureSharpness,
    RayTracing,
    RtOffLight,
    ScreenEffect(u8),
    FgAuto,
    CapFrames,
    DlssRr,
    AntiLag,
    FrameWarp,
    FrameWarpReach,
    FrameWarpEdges,
    DlssFgRoute,
    XefgMfg,
    MfgUnlocker,
    BackgroundCap,
    Vrr,
    FirstPerson,
    FirstPersonFov,
    FovOnFoot,
    FovVehicle,
    RainFix,
    Priority,
    Cores,
    Ecores,
    PipelineWorkers,
    KeepAwake,
    Switch(u8),
    Perf,
    View,
    Corner,
    LargeFigure,
    FlowShown,
    SimpleClose,
    SimpleBackground,
    SimpleTopCenter,
    SimpleFps,
    Opacity,
    PanelScale,
    Section(u8),
    CycleKey,
    Hotkey,
    ShaderBadge,
    Alerts,
    PrepOverlay,
    BenchSize,
    BenchPlace,
    Measure,
    Limiter,
    KeyLayout,
    KeyContext,
    PadContext,
    Bind(Action),
    NativeKbm,
    ResetKeys,
    PadButton(padmap::Button),
    ResetPad,
    IgnoreKbm,
    MouseEnabled,
    MouseSensitivity,
    MouseInvert,
    WheelInvert,
    WheelZoom,
    VehicleCamera,
    PadMenu,
    Prompts,
    PadTriggers,
    PadIntensity,
    PadLight,
    PadHaptics,
    PadVibration,
    Input(input_rows::InputRow),
    SoundDevice,
    SoundVolume,
    SoundMute,
    SoundChannels,
    SoundLatency,
    Language,
    Dlc,
    DlcAddon(u8),
    Restart,
    About(u8),
    BodyWho,
    BodyReset,
    Body(u8),
    Fx(u8),
    AchFilter,
    AchTrophy,
    AchEntry(u8),
    AchInfo(u8),
}

pub(super) const ABOUT: [&str; 4] = ["version", "authors", "license", "third_party"];
pub(super) const NO_KEY: &str = "\u{2014}";

pub(super) fn about(at: usize) -> String {
    match ABOUT[at] {
        "version" => coroq_base::DISPLAY_VERSION.into(),
        word => tr(&format!("menu.about.{word}.value")),
    }
}

impl Item {
    pub(super) fn key(self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }

    pub(super) fn id(self, s: &State) -> Option<&'static str> {
        Some(match self {
            Item::Setting(i) => s.opts[i].def.key,
            Item::Together(at) => placement::table().together[usize::from(at)].name,
            Item::Switch(at) => super::super::switches::SWITCHES[usize::from(at)].key,
            Item::Language => "language",
            Item::Console => "console_request",
            Item::Sharpening => "upscaler_sharpening",
            Item::DlssModel => "dlss_preset",
            Item::DlssRr if regeneration::provider().is_some() => "fsr_rr",
            Item::DlssRr => "dlss_rr",
            Item::RtOffLight => "rt_off_light",
            Item::WideUi => "display.wide_ui",
            Item::ColorFilter => "display.color_filter",
            Item::HdrLook => "display.hdr_look",
            Item::HdrPeak => "display.hdr_peak",
            Item::HdrPaper => "display.hdr_paper_white",
            Item::HdrBlack => "display.hdr_black",
            Item::FirstPersonFov => "first_person_fov",
            Item::FrameWarp => "frame_warp",
            Item::FrameWarpReach => "frame_warp_reach",
            Item::FrameWarpEdges => "frame_warp_edges",
            Item::MfgUnlocker => "mfg_unlocker",
            Item::DlssFgRoute => "dlss_fg_rtx2030",
            Item::XefgMfg => "xefg_mfg",
            Item::NativeKbm => "keys.native.enabled",
            Item::PadIntensity => "dualsense.trigger_intensity",
            Item::Input(row) => return input_rows::id(row),
            _ => return None,
        })
    }
}

pub(super) fn launch(s: &State) -> editor::Launch {
    s.menu.launch.unwrap_or_else(editor::startup)
}

pub(super) fn option(s: &State, key: &str) -> Option<usize> {
    s.opts.iter().position(|o| o.def.key == key)
}

pub(super) fn wanted(s: &State, i: usize) -> Pick {
    s.menu.staged.get(i).unwrap_or(s.opts[i].wanted)
}

pub(super) fn word(s: &State, key: &str) -> Option<&'static str> {
    let i = option(s, key)?;
    choices::in_force(s, i).map(|k| s.opts[i].def.choices[k].text)
}

pub(super) fn number(text: &str) -> String {
    if lang::current().comma() { text.replace('.', ",") } else { text.to_owned() }
}

pub(super) fn size_words([w, h]: [u32; 2]) -> String {
    format!("{w} \u{d7} {h}")
}

pub(super) fn render_size(part: f32) -> [u32; 2] {
    let [w, h] = coroq_gpu::presentation::upscale::dlss::output_size();
    let (rw, rh) = coroq_gpu::presentation::upscale::dlss::render_size_for(w as i32, h as i32, part);
    [rw as u32, rh as u32]
}

fn bind_label(name: &str) -> String {
    let family = match last_family() {
        Family::PlayStation => Some("ps"),
        Family::Nintendo => Some("nx"),
        Family::Xbox => None,
    };
    family
        .and_then(|f| locale::get(lang::current(), &format!("bind.{f}.{name}")))
        .map_or_else(|| tr(&format!("bind.{name}")), str::to_owned)
}

pub(super) fn action_label(action: Action) -> String {
    bind_label(action.name())
}

pub(super) fn pad_label(b: padmap::Button) -> String {
    bind_label(b.action_name())
}

pub(super) fn pad_map(s: &State, p: &profile::Profile) -> padmap::PadMap {
    if *profile::PAD_FIXED { padmap::PadMap::OWN } else { *p.pad_layout(s.menu.pad_context) }
}

pub(super) fn key_names(s: &State, p: &profile::Profile, action: Action) -> [String; 2] {
    let context = placement::steering_context(s.menu.key_context, action);
    p.layout(context).keys(action).map(|k| if k == 0 { NO_KEY.into() } else { bindings::key_label(k) })
}

pub(super) fn pad_menu_name(way: MenuOpen) -> String {
    match way {
        MenuOpen::Auto => tr("menu.pad.open.auto"),
        MenuOpen::Guide => tr("menu.pad.open.guide"),
        MenuOpen::ViewMenu => match last_family() {
            Family::PlayStation => format!("{} + Options", tr("menu.pad.create")),
            Family::Nintendo => "\u{2212} + +".into(),
            Family::Xbox => tr("menu.pad.open.view_menu"),
        },
        MenuOpen::Off => tr("off"),
    }
}

fn vehicle_camera_key(mode: VehicleCamera) -> &'static str {
    match mode {
        VehicleCamera::Auto => "menu.mouse.vehicle_camera.auto",
        VehicleCamera::Free => "menu.mouse.vehicle_camera.free",
        VehicleCamera::Console => "menu.mouse.vehicle_camera.console",
    }
}

fn preset_layout(p: &profile::Profile, modern: bool) -> bool {
    if p.legacy_extras.0 {
        return false;
    }
    let foot = if modern { bindings::Bindings::action() } else { bindings::Bindings::indica() };
    if !p.keys.same_pad_keys(&foot) || p.keys.keys(Action::Walk) != foot.keys(Action::Walk) {
        return false;
    }
    // Legacy preset extras never count as a preset layout; a user's other
    // extra keys (SteadyAim, MouseSteer and so on) are ignored as in the launcher.
    if p.keys.keys(Action::Sprint) != [0, 0] {
        return false;
    }
    for context in bindings::Context::ALL.into_iter().skip(1) {
        let want = if modern { bindings::Bindings::of_context(context) } else { bindings::Bindings::indica_context(context) };
        if !p.layout(context).same_pad_keys(&want) {
            return false;
        }
    }
    let aircraft = p.layout(bindings::Context::Aircraft);
    let stock_aircraft = bindings::Bindings::of_context(bindings::Context::Aircraft);
    if aircraft.keys(Action::YawLeft) != stock_aircraft.keys(Action::YawLeft)
        || aircraft.keys(Action::YawRight) != stock_aircraft.keys(Action::YawRight)
        || aircraft.keys(Action::RollLeft) != [0, 0]
        || aircraft.keys(Action::RollRight) != [0, 0]
        || aircraft.keys(Action::AircraftFire) != [0, 0]
    {
        return false;
    }
    true
}

pub(super) fn key_layout(p: &profile::Profile) -> Option<usize> {
    if p.mouse.enabled && p.on_foot.walk == OnFootSettings::WALK {
        if preset_layout(p, false) {
            return Some(0);
        }
        if p.preset_signature.0 && preset_layout(p, true) {
            return Some(1);
        }
    }
    None
}
