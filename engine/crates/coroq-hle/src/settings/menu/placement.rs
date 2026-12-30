// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use coroq_game::settings::PLAYER_OPTIONS;
use coroq_gpu::overlay::menu::{GAP, Kind, Well};
use serde_json::Value;

use super::super::bindings::{self, Action, Context};
use super::super::profile_text::{Steer, VehicleKind};
use super::super::{State, addons, editor, padmap, profile, switches};
use super::model::{self, Item, input_rows::InputRow};

static CONTRACT: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../graphics_contract.json")).expect("the settings contract is JSON"));

pub(in crate::settings) fn contract() -> &'static Value {
    &CONTRACT
}

pub(super) fn words(value: &'static Value) -> impl Iterator<Item = &'static str> {
    value.as_array().into_iter().flatten().filter_map(Value::as_str)
}

pub(super) const QUICK: usize = 0;
pub(super) const GRAPHICS: usize = 1;
pub(super) const DISPLAY: usize = 2;
/// Displayed Achievements page index when the gate is on (inserted before System).
pub(super) const ACHIEVEMENTS: usize = 8;

pub(super) fn page_count(ach: bool) -> usize {
    table().pages.len() + usize::from(ach)
}

/// Maps a displayed page index (with Achievements inserted before the last page
/// when the gate is on) to one of the static table pages.
fn table_page(ach: bool, page: usize) -> Option<usize> {
    let pages = &table().pages;
    if !ach {
        return (page < pages.len()).then_some(page);
    }
    let split = pages.len().saturating_sub(1);
    if page < split {
        (page < pages.len()).then_some(page)
    } else if page == split {
        None
    } else {
        let at = page - 1;
        (at < pages.len()).then_some(at)
    }
}

pub(super) fn display_page(ach: bool, table_page: usize) -> usize {
    if ach && table_page >= table().pages.len().saturating_sub(1) { table_page + 1 } else { table_page }
}

pub(super) fn page_label(ach: bool, page: usize) -> &'static str {
    if ach && page == ACHIEVEMENTS {
        return "menu.tab.achievements";
    }
    table_page(ach, page).and_then(|at| table().pages.get(at).copied()).unwrap_or("")
}

pub(super) struct Group {
    pub name: &'static str,
    pub page: usize,
    pub label: Option<&'static str>,
    pub fold: bool,
    pub within: Option<usize>,
    pub support: bool,
    pub rows: Vec<&'static str>,
    pub launcher: Vec<&'static str>,
    pub shortcuts: Vec<&'static str>,
}

pub(super) struct Level {
    pub word: &'static str,
    pub values: Vec<(usize, usize)>,
}

pub(super) struct Together {
    pub name: &'static str,
    pub levels: Vec<Level>,
}

pub(super) struct Apart {
    pub with: &'static str,
    pub at: Vec<&'static Value>,
    pub only: Option<&'static Value>,
    pub but_with: Option<&'static str>,
    pub why: &'static str,
}

pub(super) struct Absent {
    pub card: Option<&'static str>,
    pub why: &'static str,
}

pub(super) struct Table {
    pub pages: Vec<&'static str>,
    pub groups: Vec<Group>,
    pub together: Vec<Together>,
    pub needs: BTreeMap<&'static str, Vec<(&'static str, &'static Value)>>,
    pub apart: BTreeMap<&'static str, Vec<Apart>>,
    pub absent: BTreeMap<&'static str, Absent>,
    pub kept_back: BTreeSet<&'static str>,
    others: Vec<usize>,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| read(contract()));

pub(super) fn table() -> &'static Table {
    &TABLE
}

fn option(key: &str) -> Option<usize> {
    PLAYER_OPTIONS.iter().position(|option| option.key == key)
}

fn read(contract: &'static Value) -> Table {
    let menu = &contract["menu"];
    let mut pages = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    for (page, entry) in menu["pages"].as_array().into_iter().flatten().enumerate() {
        pages.push(entry["label"].as_str().unwrap_or_default());
        for group in entry["groups"].as_array().into_iter().flatten() {
            let within = group["within"].as_str().and_then(|outer| groups.iter().position(|g| g.name == outer));
            groups.push(Group {
                name: group["group"].as_str().unwrap_or_default(),
                page,
                label: group["label"].as_str(),
                fold: group["fold"].as_bool() == Some(true),
                within,
                support: group["tag"].as_str() == Some("support"),
                rows: words(&group["rows"]).collect(),
                launcher: words(&group["launcher"]).collect(),
                shortcuts: words(&group["shortcuts"]).collect(),
            });
        }
    }
    let page = pages.len() - 1;
    pages.splice(page..page, ["menu.tab.candyfx", "menu.tab.candybody"]);
    groups.iter_mut().filter(|group| group.page == page).for_each(|group| group.page += 2);
    groups.extend(candyfx(page));
    groups.extend(candybody(page + 1));
    let together = menu["together"].as_object().into_iter().flatten().map(|(name, levels)| together(name, levels)).collect();
    let named: BTreeSet<&str> = groups.iter().flat_map(|g| g.rows.iter().copied()).chain(words(&menu["unread"])).collect();
    let others = (0..PLAYER_OPTIONS.len()).filter(|&i| !named.contains(PLAYER_OPTIONS[i].key)).collect();
    let needed = |needs: &'static Value| needs.as_object().into_iter().flatten().map(|(key, value)| (key.as_str(), value)).collect();
    let needs = menu["needs"].as_object().into_iter().flatten().map(|(row, needs)| (row.as_str(), needed(needs))).collect();
    let apart = menu["apart"].as_object().into_iter().flatten();
    let apart = apart.map(|(row, rules)| (row.as_str(), rules.as_array().into_iter().flatten().map(rule).collect())).collect();
    let absent = menu["absent"].as_object().into_iter().flatten();
    let absent = absent.map(|(row, said)| (row.as_str(), Absent { card: said["card"].as_str(), why: said["why"].as_str().unwrap_or_default() })).collect();
    let shown = |variable: &Value| variable.as_str().and_then(|name| std::env::var(name).ok()).is_some_and(|v| v.trim() == "1");
    let kept_back = menu["kept_back"].as_object().into_iter().flatten();
    let kept_back = kept_back.filter(|(_, variable)| !shown(variable)).map(|(row, _)| row.as_str()).collect();
    Table { pages, groups, together, needs, apart, absent, kept_back, others }
}

fn rule(rule: &'static Value) -> Apart {
    let word = |key: &str| rule[key].as_str().unwrap_or_default();
    let at = rule["at"].as_array().map_or_else(|| vec![&rule["at"]], |values| values.iter().collect());
    Apart { with: word("with"), at, only: rule.get("while"), but_with: rule["but_with"].as_str(), why: word("why") }
}

/// A group of the Candy pages. They are in code, not in the contract: that file is the launcher's too.
fn own_group(page: usize, name: &'static str, label: Option<&'static str>, fold: bool, rows: Vec<&'static str>) -> Group {
    Group { name, page, label, fold, within: None, support: false, rows, launcher: Vec::new(), shortcuts: Vec::new() }
}

/// IndicaFX's page. The details, which it is mostly for, stay open.
fn candyfx(page: usize) -> impl Iterator<Item = Group> {
    use crate::candyfx::{Part, ROWS};
    [
        ("fx", Some("candyfx.heading"), Part::Main),
        ("fx_detail", Some("candyfx.part.detail"), Part::Detail),
        ("fx_light", Some("candyfx.part.light"), Part::Light),
        ("fx_colour", Some("candyfx.part.colour"), Part::Colour),
        ("fx_calm", Some("candyfx.part.calm"), Part::Calm),
        ("fx_glass", Some("candyfx.part.glass"), Part::Glass),
        ("fx_road", Some("candyfx.part.road"), Part::Road),
    ]
    .into_iter()
    .map(move |(name, label, part)| {
        let rows = ROWS.iter().filter(|row| row.part == part).map(|row| row.id).collect();
        own_group(page, name, label, !matches!(part, Part::Main | Part::Detail), rows)
    })
}

/// CandyBody's page, before the last one.
fn candybody(page: usize) -> impl Iterator<Item = Group> {
    use crate::body_shape::{BODY, Region};
    let group = move |name, label: Option<&'static str>, rows| own_group(page, name, label, label.is_some(), rows);
    let regions = [
        ("body_chest", "candybody.part.chest", Region::Chest),
        ("body_hips", "candybody.part.hips", Region::Hips),
        ("body_legs", "candybody.part.legs", Region::Legs),
        ("body_waist", "candybody.part.waist", Region::Waist),
        ("body_back", "candybody.part.back", Region::Back),
        ("body_arms", "candybody.part.arms", Region::Arms),
        ("body_neck", "candybody.part.neck", Region::Neck),
    ];
    let parts = move |region| BODY.iter().filter(|p| p.region == region).map(|p| p.key).collect();
    std::iter::once(group("body", None, vec!["candybody.who", "candybody.reset"]))
        .chain(regions.into_iter().map(move |(name, label, region)| group(name, Some(label), parts(region))))
}

fn together(name: &'static str, levels: &'static Value) -> Together {
    let mut found: Vec<Level> = levels
        .as_object()
        .into_iter()
        .flatten()
        .map(|(word, values)| Level {
            word,
            values: values
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(key, value)| {
                    let i = option(key)?;
                    Some((i, PLAYER_OPTIONS[i].choices.iter().position(|c| Some(c.text) == value.as_str())?))
                })
                .collect(),
        })
        .collect();
    found.sort_by_key(|level| level.values.iter().map(|&(_, k)| k).sum::<usize>());
    Together { name, levels: found }
}

pub(super) fn items_of(s: &State, id: &str, out: &mut Vec<Item>) {
    let one = match id {
        "preset" => Item::Picker,
        "display.mode" => Item::Display,
        "display.shape" => Item::Shape,
        "display.wide_ui" => Item::WideUi,
        "display.aspect" => Item::Aspect,
        "display.tearing" => Item::Tearing,
        "display.hdr" => Item::Hdr,
        "display.color_filter" => Item::ColorFilter,
        "display.hdr_look" => Item::HdrLook,
        "display.hdr_peak" => Item::HdrPeak,
        "display.hdr_paper_white" => Item::HdrPaper,
        "display.hdr_black" => Item::HdrBlack,
        "upscaler_sharpening" => Item::Sharpening,
        "reflex" => {
            out.extend(option(id).map(Item::Setting));
            Item::AntiLag
        }
        "ray_tracing_mode" => Item::RayTracing,
        "rt_off_light" => Item::RtOffLight,
        "dlss_rr" => Item::DlssRr,
        "frame_generation_auto" => Item::FgAuto,
        "frame_rate_cap_frames" => Item::CapFrames,
        "anisotropic_filtering" => Item::Anisotropy,
        "texture_sharpness" => Item::TextureSharpness,
        "rain_fix" => Item::RainFix,
        "dlss_preset" => Item::DlssModel,
        "frame_warp" => Item::FrameWarp,
        "frame_warp_reach" => Item::FrameWarpReach,
        "frame_warp_edges" => Item::FrameWarpEdges,
        "mfg_unlocker" => Item::MfgUnlocker,
        "dlss_fg_rtx2030" => Item::DlssFgRoute,
        "xefg_mfg" => Item::XefgMfg,
        "background_frame_cap" => Item::BackgroundCap,
        "frame_rate_vrr" => Item::Vrr,
        "vram_limit_mb" => Item::Vram,
        "alias_share" => Item::AliasShare,
        "texture_budget" => Item::TextureBudget,
        "first_person" => Item::FirstPerson,
        "first_person_fov" => Item::FirstPersonFov,
        "fov_on_foot" => Item::FovOnFoot,
        "fov_vehicle" => Item::FovVehicle,
        "keys.layout" => Item::KeyLayout,
        "keys.context" => Item::KeyContext,
        "keys.reset" => Item::ResetKeys,
        "keys.native.enabled" => Item::NativeKbm,
        "keys.MouseSteer" => Item::Bind(Action::MouseSteer),
        "keys.*" => {
            let own = Action::extras(s.menu.key_context).iter().copied().filter(|&action| action != Action::MouseSteer);
            out.extend(Action::PAD.into_iter().chain(own).map(Item::Bind));
            return;
        }
        "on_foot.sprint_mode" => Item::Input(InputRow::SprintMode),
        "on_foot.walk_scale" => Item::Input(InputRow::WalkScale),
        "on_foot.aim" => Item::Input(InputRow::AimMode),
        "mouse.enabled" => Item::MouseEnabled,
        "mouse.sensitivity" => Item::MouseSensitivity,
        "mouse.invert_y" => Item::MouseInvert,
        "mouse.vehicle_camera" => Item::VehicleCamera,
        "mouse.scope_sensitivity" => Item::Input(InputRow::ScopeSensitivity),
        "mouse.steady_aim" => Item::Input(InputRow::SteadyAim),
        "mouse.vehicle_sensitivity" => Item::Input(InputRow::VehicleSensitivity),
        "mouse.vertical_sensitivity" => Item::Input(InputRow::VerticalSensitivity),
        "mouse.wheel_invert" => Item::WheelInvert,
        "mouse.wheel_zoom" => Item::WheelZoom,
        "mouse.car_camera" => Item::Input(InputRow::Camera(VehicleKind::Car)),
        "mouse.bike_camera" => Item::Input(InputRow::Camera(VehicleKind::Bike)),
        "mouse.boat_camera" => Item::Input(InputRow::Camera(VehicleKind::Boat)),
        "mouse.plane_camera" => Item::Input(InputRow::Camera(VehicleKind::Plane)),
        "mouse.helicopter_camera" => Item::Input(InputRow::Camera(VehicleKind::Helicopter)),
        "steering.vehicle" => Item::Input(InputRow::SteerMode(Steer::Vehicle)),
        "steering.vehicle_speed" => Item::Input(InputRow::SteerSpeed(Steer::Vehicle)),
        "steering.bike_lean" => Item::Input(InputRow::BikeLean),
        "steering.key_ramp" => Item::Input(InputRow::KeySteer),
        "steering.gas_ramp" => Item::Input(InputRow::KeyGas),
        "steering.boat" => Item::Input(InputRow::SteerMode(Steer::Boat)),
        "steering.boat_speed" => Item::Input(InputRow::SteerSpeed(Steer::Boat)),
        "steering.aircraft" => Item::Input(InputRow::SteerMode(Steer::Aircraft)),
        "steering.aircraft_speed" => Item::Input(InputRow::SteerSpeed(Steer::Aircraft)),
        "steering.aircraft_yaw" => Item::Input(InputRow::FlyAxis),
        "steering.aircraft_invert" => Item::Input(InputRow::FlyInvert),
        "sticks.left_sensitivity" => Item::Input(InputRow::LeftStick),
        "sticks.left_curve" => Item::Input(InputRow::LeftCurve),
        "sticks.right_sensitivity" => Item::Input(InputRow::RightStick),
        "sticks.right_curve" => Item::Input(InputRow::RightCurve),
        "dualsense.trigger_intensity" => Item::PadIntensity,
        "dualsense.trigger_vibration" => Item::Input(InputRow::TriggerVibration),
        "dualsense.haptics" => Item::PadHaptics,
        "dualsense.touchpad" => Item::Input(InputRow::Touchpad),
        "dualsense.speed_limiter" => Item::Input(InputRow::SpeedLimiter),
        "dualsense.touch_map" => Item::Input(InputRow::TouchMap),
        "dualsense.light_rest" => Item::Input(InputRow::LightRest),
        "dualsense.light_brightness" => Item::Input(InputRow::LightBrightness),
        "dualsense.wanted_stars" => Item::Input(InputRow::WantedStars),
        "dualsense.speaker" => Item::Input(InputRow::Speaker),
        "dualsense.speaker_volume" => Item::Input(InputRow::SpeakerVolume),
        "dualsense.speaker_phone" => Item::Input(InputRow::SpeakerPhone),
        "dualsense.speaker_radio" => Item::Input(InputRow::SpeakerRadio),
        "dualsense.vibration_intensity" => Item::PadVibration,
        "dualsense.adaptive_triggers" => Item::PadTriggers,
        "dualsense.light_bar" => Item::PadLight,
        "pad.menu_open" => Item::PadMenu,
        "pad.ignore_kbm" => Item::IgnoreKbm,
        "pad.bumper_yaw" => Item::Input(InputRow::BumperYaw),
        "pad.reset" => Item::ResetPad,
        "pad.context" => Item::PadContext,
        "pad.*" => {
            out.extend(padmap::Button::ALL.map(Item::PadButton));
            return;
        }
        "prompts.style" => Item::Prompts,
        "audio.device" => Item::SoundDevice,
        "audio.volume" => Item::SoundVolume,
        "audio.mute_unfocused" => Item::SoundMute,
        "audio.channels" => Item::SoundChannels,
        "audio.latency" => Item::SoundLatency,
        "overlay.shown" => Item::Perf,
        "overlay.view" => Item::View,
        "overlay.corner" => Item::Corner,
        "overlay.large_figure" => Item::LargeFigure,
        "overlay.flow_shown" => Item::FlowShown,
        "overlay.cycle_key" => Item::CycleKey,
        "overlay.key" => Item::Hotkey,
        "overlay.alerts" => Item::Alerts,
        "overlay.shader_badge" => Item::ShaderBadge,
        "overlay.opacity" => Item::Opacity,
        "overlay.scale" => Item::PanelScale,
        "overlay.simple_background" => Item::SimpleBackground,
        "overlay.simple_top_center" => Item::SimpleTopCenter,
        "overlay.simple_fps" => Item::SimpleFps,
        "overlay.simple_close" => Item::SimpleClose,
        "overlay.prep_overlay" => Item::PrepOverlay,
        "overlay.sections" => {
            out.extend((0..profile::SECTIONS.len() as u8).map(Item::Section));
            return;
        }
        "overlay.bench_size" => Item::BenchSize,
        "overlay.bench_position" => Item::BenchPlace,
        "overlay.measure" => Item::Measure,
        "overlay.limiter" => Item::Limiter,
        "language" => Item::Language,
        "console_request" => Item::Console,
        "dlc.enabled" => Item::Dlc,
        "restart" => Item::Restart,
        "candybody.who" => Item::BodyWho,
        "candybody.reset" => Item::BodyReset,
        "process_priority" => Item::Priority,
        "cpu_placement" => Item::Cores,
        "efficient_cores" => Item::Ecores,
        "pipeline_workers" => Item::PipelineWorkers,
        "keep_awake" => Item::KeepAwake,
        "*" => {
            out.extend(table().others.iter().copied().map(Item::Setting));
            return;
        }
        _ => {
            let effect = || editor::SCREEN_EFFECTS.iter().position(|(key, _)| *key == id).map(|at| Item::ScreenEffect(at as u8));
            let group = || table().together.iter().position(|t| t.name == id).map(|at| Item::Together(at as u8));
            let addon = || id.strip_prefix("dlc.").and_then(addons::by_name).map(|at| Item::DlcAddon(at as u8));
            let about = || id.strip_prefix("about.").and_then(|word| model::ABOUT.iter().position(|w| *w == word)).map(|at| Item::About(at as u8));
            let body = || crate::body_shape::BODY.iter().position(|p| p.key == id).map(|at| Item::Body(at as u8));
            let look = || crate::candyfx::ROWS.iter().position(|row| row.id == id).map(|at| Item::Fx(at as u8));
            let switch = || switches::of(id).map(|at| Item::Switch(at as u8));
            out.extend(option(id).map(Item::Setting).or_else(switch).or_else(effect).or_else(group).or_else(addon).or_else(about).or_else(body).or_else(look));
            return;
        }
    };
    out.push(one);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Slot {
    pub item: Item,
    pub kind: Kind,
    pub depth: u8,
    pub y: f32,
    pub fold: Option<usize>,
}

impl Slot {
    pub(super) fn takes_focus(&self) -> bool {
        !matches!(self.kind, Kind::Heading { .. } | Kind::Banner)
    }

    pub(super) fn bottom(&self) -> f32 {
        self.y + self.kind.height()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Laid {
    pub slots: Vec<Slot>,
    pub wells: Vec<Well>,
    pub length: f32,
}

const UNDER_PRESET: f32 = 12.;
const OVER_FOLD: f32 = 8.;
const UNDER_WELL: f32 = 6.;
const END: f32 = 8.;

impl Laid {
    pub(super) fn position(&self, item: Item) -> Option<usize> {
        self.slots.iter().position(|slot| slot.item == item)
    }

    pub(super) fn push(&mut self, item: Item, kind: Kind, depth: u8, fold: Option<usize>) {
        let first = self.slots.is_empty();
        let kind = if let Kind::Heading { .. } = kind { Kind::Heading { first } } else { kind };
        let gap = match (self.slots.last().map(|slot| slot.kind), kind) {
            (None, _) => 0.,
            (Some(Kind::Preset), _) => UNDER_PRESET,
            (Some(Kind::Row | Kind::Noted), Kind::Fold { .. }) if depth == 0 => OVER_FOLD,
            _ => GAP,
        };
        let y = self.slots.last().map_or(0., Slot::bottom) + gap;
        self.slots.push(Slot { item, kind, depth, y, fold });
        self.length = y + kind.height() + END;
    }
}

fn groups_of(page: usize) -> impl Iterator<Item = (usize, &'static Group)> {
    table().groups.iter().enumerate().filter(move |(_, group)| group.page == page)
}

pub(super) fn rows_of(s: &State, group: &Group) -> Vec<Item> {
    let mut items = Vec::new();
    for id in group.rows.iter().chain(&group.shortcuts) {
        items_of(s, id, &mut items);
    }
    items.retain(|&item| model::visible(s, item));
    items
}

pub(super) fn inside(s: &State, fold: usize) -> Vec<Item> {
    let table = table();
    let mut items = rows_of(s, &table.groups[fold]);
    for (at, group) in table.groups.iter().enumerate().filter(|(_, group)| group.within == Some(fold)) {
        items.extend(if group.fold { inside(s, at) } else { rows_of(s, group) });
    }
    items
}

pub(super) fn page(s: &State, page: usize) -> Laid {
    if s.menu.ach_gate && page == ACHIEVEMENTS {
        return super::achievements::laid(s);
    }
    let mut laid = Laid::default();
    let Some(page) = table_page(s.menu.ach_gate, page) else { return laid };
    for (at, group) in groups_of(page).filter(|(_, group)| group.within.is_none()) {
        place(s, &mut laid, at, group, 0);
    }
    laid
}

fn place(s: &State, laid: &mut Laid, at: usize, group: &'static Group, depth: u8) {
    if group.fold {
        if inside(s, at).is_empty() {
            return;
        }
        let open = s.menu.folds & (1 << at) != 0;
        laid.push(Item::Fold(at as u8), Kind::Fold { open }, depth, group.within);
        if !open {
            return;
        }
        let top = laid.slots.last().map_or(0., |slot| slot.y);
        for item in rows_of(s, group) {
            laid.push(item, kind_of(item), depth + 1, Some(at));
        }
        for (inner, nested) in groups_of(group.page).filter(|(_, nested)| nested.within == Some(at)) {
            place(s, laid, inner, nested, depth + 1);
        }
        let bottom = laid.slots.last().map_or(0., Slot::bottom).max(laid.wells.last().map_or(0., |well| well.bottom)) + UNDER_WELL;
        laid.wells.push(Well { key: Item::Fold(at as u8).key(), depth, top, bottom });
        laid.length = laid.length.max(bottom + END);
        return;
    }
    let rows = rows_of(s, group);
    if rows.is_empty() {
        return;
    }
    if group.label.is_some() {
        laid.push(Item::Title(at as u8), Kind::Heading { first: false }, depth, group.within);
    }
    for item in rows {
        laid.push(item, kind_of(item), depth, group.within);
    }
}

fn kind_of(item: Item) -> Kind {
    match item {
        Item::Picker => Kind::Preset,
        _ if model::line(item).is_some() => Kind::Noted,
        _ => Kind::Row,
    }
}

pub(super) fn found(items: &[Item]) -> Laid {
    let mut laid = Laid::default();
    for &item in items {
        laid.push(item, Kind::Found, 0, None);
    }
    laid
}

pub(super) struct Home {
    pub page: usize,
    pub folds: Vec<usize>,
}

pub(super) fn home(s: &State, item: Item) -> Option<Home> {
    let groups = &table().groups;
    let at = groups.iter().position(|group| {
        let mut items = Vec::new();
        group.rows.iter().for_each(|id| items_of(s, id, &mut items));
        items.contains(&item)
    })?;
    let mut folds = Vec::new();
    let mut next = Some(at);
    while let Some(at) = next {
        if groups[at].fold {
            folds.insert(0, at);
        }
        next = groups[at].within;
    }
    Some(Home { page: display_page(s.menu.ach_gate, groups[at].page), folds })
}

pub(super) fn path(s: &State, item: Item) -> String {
    let table = table();
    let holds = |group: &Group| {
        let mut items = Vec::new();
        group.rows.iter().for_each(|id| items_of(s, id, &mut items));
        items.contains(&item)
    };
    let Some(at) = table.groups.iter().position(holds) else { return String::new() };
    let mut names: Vec<String> = Vec::new();
    let mut next = Some(at);
    while let Some(at) = next {
        names.extend(table.groups[at].label.map(model::tr));
        next = table.groups[at].within;
    }
    names.push(model::tr(table.pages[table.groups[at].page]));
    names.reverse();
    names.dedup();
    names.join(" \u{203a} ")
}

pub(super) fn all(s: &State) -> impl Iterator<Item = Item> {
    table().groups.iter().flat_map(|group| {
        let mut items = Vec::new();
        group.rows.iter().for_each(|id| items_of(s, id, &mut items));
        items
    })
}

pub(super) fn everywhere(s: &State) -> impl Iterator<Item = Item> {
    all(s).filter(|&item| model::visible(s, item))
}

pub(super) fn that_sets(s: &State, key: &str) -> Option<Item> {
    let mut items = Vec::new();
    let row = contract()["menu"]["beside"].get(key).and_then(Value::as_str);
    items_of(s, row.or_else(|| key.strip_prefix("title_settings.")).unwrap_or(key), &mut items);
    items.first().copied()
}

pub(super) fn label_of(id: &str) -> Option<&'static str> {
    contract()["menu"]["names"].get(id)?.as_str()
}

pub(super) fn flag_of(id: &str) -> Option<&'static str> {
    contract()["menu"]["flags"].get(id)?.as_str()
}

pub(super) fn steering_context(chosen: Context, action: Action) -> Context {
    let at_the_wheel = matches!(chosen, Context::Vehicle | Context::Boat | Context::Aircraft);
    if action == Action::MouseSteer && !at_the_wheel && bindings::contexts_on() { Context::Vehicle } else { chosen }
}
