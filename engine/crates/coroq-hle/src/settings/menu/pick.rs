// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use std::io;
use std::path::Path;
use std::time::Instant;

use coroq_game::settings::Target;
use serde_json::{Map, Value, json};

use super::super::bindings::{Base, Bindings, Context};
use super::super::padmap::PAD_CONTEXTS;
use super::super::profile_text::{MenuOpen, MouseSettings, OnFootSettings, PadEffectSettings, PresetFlag, PresetSignature, Profile, PromptStyle, VehicleCamera};
use super::super::quality_change::{self, Stage};
use super::super::{Opt, Pick, State, editor, graphics, graphics_live, lang, profile, switches};
use super::model::choices::{self, CHANNELS, Entry, LATENCIES, PANEL_SCALES, ULTRA_QUALITY, VOLUME_STEP};
use super::model::input_rows::{self, InputRow};
use super::model::sharpening::{self, Filter};
use super::model::sizes::{Size, Way};
use super::model::{self, Item, card, tell, timing};
use super::placement::{self, DISPLAY, GRAPHICS};
use super::refused;
use coroq_gpu::overlay::{self, menu::Timing};
use coroq_gpu::presentation::framegen::offer::Tier;
use coroq_gpu::presentation::{
    antilag, color_filter,
    display::{self, Aspect, Mode, Shape, WideUi},
    hdr,
    low_latency::Row,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Change {
    pub picks: Vec<(usize, Pick)>,
    pub fields: Vec<(String, Option<Value>)>,
}

impl Change {
    fn field(key: &str, value: Value) -> Change {
        Change { picks: Vec::new(), fields: vec![(key.to_owned(), Some(value))] }
    }

    fn display((key, value): (&str, Value)) -> Change {
        Change::field(&format!("display.{key}"), value)
    }

    pub(super) fn join(&mut self, other: Change) {
        self.picks.extend(other.picks);
        self.fields.extend(other.fields);
    }

    fn is_empty(&self) -> bool {
        self.picks.is_empty() && self.fields.is_empty()
    }
}

pub(super) fn put_field(fields: &mut Map<String, Value>, path: &str, value: Option<Value>) -> io::Result<()> {
    let (block, key) = match path.split_once('.') {
        Some((name, key)) => (editor::block(fields, name)?, key),
        None => (fields, path),
    };
    match value {
        Some(value) => block.insert(key.to_owned(), value),
        None => block.remove(key),
    };
    Ok(())
}

fn place(s: &State, key: &str, text: &str) -> Option<(usize, Pick)> {
    let i = model::option(s, key)?;
    let k = s.opts[i].def.choices.iter().position(|c| c.text == text)?;
    Some((i, Some(k)))
}

fn one(s: &State, i: usize, to: Pick) -> Change {
    let mut change = Change { picks: vec![(i, to)], fields: Vec::new() };
    if let Some((level, lift)) = card::latency_pick(s, i, to) {
        change.fields.push((editor::VENDOR_LATENCY.into(), Some(json!(level))));
        if lift {
            change.fields.push((editor::ANTI_LAG.into(), Some(json!(true))));
        }
    }
    let custom = s.opts[i].def.key == "upscaler_mode" && to.is_some_and(|k| s.opts[i].def.choices[k].text == "custom");
    if custom && choices::ultra_quality(s) {
        change.picks.extend(model::option(s, "render_scale").map(|scale| (scale, None)));
    }
    change
}

fn of_setting(s: &State, i: usize, entry: Entry) -> Change {
    match entry {
        Entry::Choice(k) => one(s, i, Some(k)),
        Entry::Maker => of_the_maker(s, i),
        Entry::Size(size) => of_size(i, size),
        Entry::UltraQuality => {
            let picks = [place(s, "render_scale", ULTRA_QUALITY), place(s, "upscaler_mode", "custom")];
            Change { picks: picks.into_iter().flatten().collect(), fields: Vec::new() }
        }
    }
}

fn of_the_maker(s: &State, i: usize) -> Change {
    let on = s.opts[i].def.choices.iter().position(|c| c.value == 1.0);
    let mut fields = vec![(editor::VENDOR_LATENCY.into(), Some(json!(true)))];
    if card::latency_beside() == Some(Row::AntiLag) && !antilag::allowed() {
        fields.push((editor::ANTI_LAG.into(), Some(json!(true))));
    }
    Change { picks: vec![(i, on)], fields }
}

fn output(size: Option<[u32; 2]>, lines: Option<u32>) -> [(String, Option<Value>); 3] {
    let field = |key: &str, value: Option<u32>| (format!("display.{key}"), value.map(|v| json!(v)));
    [field("width", size.map(|[w, _]| w)), field("height", size.map(|[_, h]| h)), field("lines", lines)]
}

pub(super) fn of_size(i: usize, size: Size) -> Change {
    let chosen = display::size_chosen().then_some(size.pixels);
    let (picks, lines) = match size.way {
        Way::Listed(k) => (vec![(i, Some(k))], None),
        Way::Lines(lines) => (Vec::new(), Some(lines)),
        Way::Screen => (Vec::new(), None),
        Way::Kept => return Change::default(),
    };
    let mut fields = output(chosen, lines).to_vec();
    if chosen.is_none() {
        fields.retain(|(_, value)| value.is_some());
    }
    Change { picks, fields }
}

pub(super) fn size_put_back(i: usize, to: Pick, size: Option<[u32; 2]>, lines: Option<u32>) -> Change {
    Change { picks: vec![(i, to)], fields: output(size, lines).to_vec() }
}

fn of_sharpening(s: &State, k: usize) -> Option<Change> {
    let (i, to, filter) = sharpening::picked(s, k)?;
    let mut change = one(s, i, to);
    match filter {
        Some(Filter::Dlss(sharpener)) => {
            let (key, value) = editor::dlss_sharpener_field(sharpener);
            change.fields.push((key.into(), Some(value)));
        }
        Some(Filter::Fsr(word)) => {
            let (key, value) = switches::field(sharpening::fsr_switch()?, word)?;
            change.fields.push((key.into(), Some(value).filter(|v| !v.is_null())));
        }
        Some(Filter::Only) | None => {}
    }
    Some(change)
}

const SHAPE: &str = "display.shape";
const ASPECT: &str = "display.aspect";

fn shape_kept(said: bool, shape: Shape) -> Option<(String, Option<Value>)> {
    (!said && shape == Shape::Screen).then(|| (SHAPE.to_owned(), Some(json!(shape.word()))))
}

fn own_shape(aspect: Option<&str>, windowed: bool) -> Vec<(String, Option<Value>)> {
    let shape = |word: Option<Value>| (SHAPE.to_owned(), word);
    match aspect.and_then(Aspect::of_word) {
        None => vec![shape(None)],
        Some(Aspect::Stretch) => vec![shape((!windowed).then(|| json!(Shape::Screen.word())))],
        Some(_) => vec![shape(None), (ASPECT.to_owned(), None)],
    }
}

pub(super) fn of(s: &State, item: Item, k: usize) -> Option<Change> {
    use coroq_gpu::memory::pager::texture_budget::WORDS;
    use coroq_gpu::textures::{anisotropy::Level, sharpness::Sharpness};
    let on = k == 1;
    let file = |key: &str, value: Value| Some(Change::field(key, value));
    match item {
        Item::Setting(i) => Some(of_setting(s, i, *choices::offered(s, i).get(k)?)),
        Item::Together(at) => {
            let level = placement::table().together[usize::from(at)].levels.get(k)?;
            Some(Change { picks: level.values.iter().map(|&(i, k)| (i, Some(k))).collect(), fields: Vec::new() })
        }
        Item::Sharpening => of_sharpening(s, k),
        Item::Tearing => file("display.tearing", json!(on)),
        Item::Shape => file(SHAPE, json!(Shape::ALL.get(k)?.word())),
        Item::WideUi => file("display.wide_ui", json!(WideUi::ALL.get(k)?.word())),
        Item::Aspect => {
            let mut change = Change::field(ASPECT, json!([Aspect::Pillarbox, Aspect::Stretch].get(k)?.word()));
            let said = editor::shared().known().is_some_and(|fields| fields.contains_key(SHAPE));
            change.fields.extend(shape_kept(said, display::next_shape()));
            Some(change)
        }
        Item::Hdr => Some(Change::display(editor::hdr_field(*hdr::Mode::ALL.get(k)?))),
        Item::ColorFilter => Some(Change::display(editor::color_filter_field(*color_filter::PERCENTS.get(k)?))),
        Item::HdrLook => Some(Change::display(editor::hdr_look_field(*hdr::Look::ALL.get(k)?))),
        Item::HdrPeak => Some(Change::display(editor::hdr_peak_field(*hdr::PEAKS.get(k)?))),
        Item::HdrPaper => Some(Change::display(editor::hdr_paper_white_field(*hdr::PAPER_WHITES.get(k)?))),
        Item::HdrBlack => Some(Change::display(editor::hdr_black_field(*hdr::BLACKS.get(k)?))),
        Item::Console => file("console_request", json!(editor::CONSOLES.get(k + 1)?)),
        Item::DlssModel => file("dlss_preset", json!(editor::PRESETS.get(k)?)),
        Item::Vram => file("vram_limit_mb", json!(choices::vram_limits(model::launch(s).limit).get(k)?)),
        Item::AliasShare => file("alias_share", json!(editor::ALIAS_SHARES.get(k)?)),
        Item::TextureBudget => {
            let word = WORDS.get(k)?;
            Some(Change { picks: Vec::new(), fields: vec![("texture_budget".to_owned(), (k != 0).then(|| json!(word)))] })
        }
        Item::Anisotropy => file(editor::ANISOTROPY, json!(Level::ALL.get(k)?.word())),
        Item::TextureSharpness => file(editor::TEXTURE_SHARPNESS, json!(Sharpness::ALL.get(k)?.word())),
        Item::RayTracing => file("ray_tracing_mode", json!(if on { "dxr" } else { "off" })),
        Item::RtOffLight => file("rt_off_light", json!(editor::RT_OFF_LIGHTS[usize::from(!on)])),
        Item::ScreenEffect(at) => file(editor::SCREEN_EFFECTS.get(usize::from(at))?.0, json!(on)),
        Item::DlssFgRoute => file("dlss_fg_rtx2030", json!(on)),
        Item::XefgMfg => file("xefg_mfg", json!(on)),
        Item::MfgUnlocker => file("mfg_unlocker", json!(on)),
        Item::FgAuto => file(editor::FG_AUTO, json!(on)),
        Item::CapFrames => file(editor::CAP_FRAMES, json!(editor::CAP_FRAMES_WORDS.get(k)?)),
        Item::AntiLag => file(editor::ANTI_LAG, json!(on)),
        Item::DlssRr => {
            let amd = coroq_gpu::presentation::upscale::regeneration::provider().is_some();
            file(if amd { editor::FSR_RR } else { editor::DLSS_RR }, json!(on))
        }
        Item::FrameWarp => file(editor::FRAME_WARP, editor::frame_warp_field(on).1),
        Item::FrameWarpReach => {
            file(editor::FRAME_WARP_REACH, editor::frame_warp_reach_field(*crate::framewarp::REACHES.get(k)?).1)
        }
        Item::FrameWarpEdges => {
            file(editor::FRAME_WARP_EDGES, editor::frame_warp_edges_field(*crate::framewarp::Edges::ALL.get(k)?).1)
        }
        Item::BackgroundCap => file(editor::BACKGROUND_CAP, json!(editor::BACKGROUND_CAPS.get(k)?)),
        Item::Vrr => file(editor::FRAME_RATE_VRR, json!(on)),
        Item::FirstPerson => file(editor::FIRST_PERSON, json!(on)),
        Item::FirstPersonFov => {
            file(editor::FIRST_PERSON_FOV, json!(crate::first_person::FIELDS_OF_VIEW.get(k).filter(|&&degrees| degrees > 0)))
        }
        Item::FovOnFoot | Item::FovVehicle => {
            let key = if item == Item::FovOnFoot { editor::FOV_ON_FOOT } else { editor::FOV_VEHICLE };
            file(key, json!(crate::camera_fov::FIELDS_OF_VIEW.get(k).filter(|&&degrees| degrees > 0)))
        }
        Item::RainFix => file(editor::RAIN_FIX, json!(on)),
        Item::Priority => file("process_priority", json!(editor::PRIORITIES.get(k)?)),
        Item::Cores => file("cpu_placement", json!(editor::PLACEMENTS.get(k)?)),
        Item::Ecores => file("efficient_cores", json!(editor::ECORES.get(k)?)),
        Item::PipelineWorkers => file("pipeline_workers", json!(editor::WORKERS.get(k)?)),
        Item::KeepAwake => file("keep_awake", json!(on)),
        Item::Switch(at) => {
            let at = usize::from(at);
            let word = choices::on_word(at).map_or(k, |yes| if on { yes } else { 1 - yes });
            let (key, value) = switches::field(at, word)?;
            Some(Change { picks: Vec::new(), fields: vec![(key.into(), Some(value).filter(|v| !v.is_null()))] })
        }
        Item::SoundVolume => file("audio.volume", json!(k.min(100 / usize::from(VOLUME_STEP)) * usize::from(VOLUME_STEP))),
        Item::SoundMute => file("audio.mute_unfocused", json!(on)),
        Item::SoundChannels => file("audio.channels", json!(CHANNELS.get(k)?.word())),
        Item::SoundLatency => file("audio.latency", json!(LATENCIES.get(k)?.word())),
        Item::SoundDevice => {
            let outputs = crate::modules::media::session::outputs();
            let (id, name) = match k.checked_sub(1) {
                Some(at) => outputs.get(at).map(|(id, name)| (json!(id), json!(name)))?,
                None => (json!("default"), Value::Null),
            };
            Some(Change {
                picks: Vec::new(),
                fields: vec![("audio.device".into(), Some(id)), ("audio.device_name".into(), Some(name))],
            })
        }
        Item::Language => file("language", json!(lang::Choice::offered().nth(k)?.name())),
        _ => None,
    }
}

/// Applies a control layout in full: Indica (k == 0) or Modern (k == 1).
/// Both match the launcher's ControlPresets.Apply effective maps on the
/// Action base. On-foot keys, the Walk extra, the vehicle and boat RB keys
/// and the legacy aircraft extras are preset-owned; user extras and
/// unrelated settings stay.
fn layout(p: &mut Profile, k: usize) {
    let modern = k == 1;
    let before = p.keys;
    let base = if modern { Bindings::action() } else { Bindings::indica() };
    p.keys = base.with_preset_extras_of(&before);
    for context in Context::ALL.into_iter().skip(1) {
        let from = *p.layout(context);
        let base = if modern { Bindings::of_context(context) } else { Bindings::indica_context(context) };
        *p.layout_mut(context) = base.with_preset_extras_of(&from);
    }
    p.base = Base::Action;
    p.on_foot.walk = OnFootSettings::WALK;
    p.mouse.enabled = true;
    p.preset_signature = PresetSignature(true);
    p.legacy_extras = PresetFlag(false);
}

pub(super) fn in_profile(p: &mut Profile, item: Item, k: usize) -> bool {
    fn at<T: Copy>(all: &[T], k: usize) -> T {
        all[k.min(all.len() - 1)]
    }
    let on = k == 1;
    match item {
        Item::View => p.advanced = on,
        Item::Corner => p.corner = k.min(3),
        Item::LargeFigure => p.large_rendered = on,
        Item::FlowShown => p.flow_shown = on,
        Item::SimpleClose => p.simple_close = on,
        Item::SimpleBackground => p.simple_background = on,
        Item::SimpleTopCenter => p.simple_top_center = on,
        Item::SimpleFps => p.simple_fps = on,
        Item::Opacity => p.opacity = at(&choices::opacity_steps(p.opacity), k),
        Item::PanelScale => p.scale = at(&PANEL_SCALES, k),
        Item::Section(n) => p.hidden = if on { p.hidden & !(1 << n) } else { p.hidden | 1 << n },
        Item::ShaderBadge => p.shader_badge = on,
        Item::Alerts => p.alerts = k.min(overlay::advisor::Mode::ALL.len() - 1),
        Item::PrepOverlay => p.prep_fullscreen = on,
        Item::BenchSize => p.bench_full = on,
        Item::BenchPlace => p.bench_place = k.min(super::super::profile_text::BENCH_PLACES.len() - 1),
        Item::KeyLayout => layout(p, k),
        Item::NativeKbm => p.native.enabled = on,
        Item::IgnoreKbm => p.ignore_kbm = on,
        Item::MouseEnabled => p.mouse.enabled = on,
        Item::MouseSensitivity => p.mouse.sensitivity = at(&MouseSettings::STEPS, k),
        Item::MouseInvert => p.mouse.invert_y = on,
        Item::WheelInvert => p.mouse.wheel_invert = on,
        Item::WheelZoom => p.mouse.wheel_zoom = on,
        Item::VehicleCamera => p.mouse.vehicle_camera = at(&VehicleCamera::ALL, k),
        Item::PadMenu => p.menu_open = at(&MenuOpen::ALL, k),
        Item::Prompts => p.prompts = at(&PromptStyle::ALL, k),
        Item::PadTriggers => p.dualsense.adaptive_triggers = on,
        Item::PadIntensity => p.dualsense.trigger_intensity = at(&PadEffectSettings::STEPS, k),
        Item::PadLight => p.dualsense.light_bar = on,
        Item::PadHaptics => p.dualsense.haptics = on,
        Item::PadVibration => p.dualsense.vibration_intensity = at(&PadEffectSettings::STEPS, k),
        Item::Input(row) => input_rows::pick(p, row, k),
        Item::Dlc => p.dlc.enabled = on,
        Item::DlcAddon(i) => p.dlc.set(usize::from(i), on),
        _ => return false,
    }
    true
}

pub(super) fn edit_profile(s: &mut State, change: impl FnOnce(&mut Profile)) -> bool {
    match profile::edit(change) {
        Ok(()) => {
            kept_apart(s, profile::refused_file());
            true
        }
        Err(e) => {
            s.menu.note = Some(refused(profile::path(), &e));
            false
        }
    }
}

pub(super) fn kept_apart(s: &mut State, refused: Option<&Path>) {
    if let Some(file) = refused {
        s.menu.note = Some(tell("menu.file_apart", &[&file.display().to_string()]));
    }
}

pub(super) fn measure(s: &mut State) {
    let on = s.menu.focus;
    s.menu.since.changed(on, super::count(Instant::now()));
}

fn tunes(s: &State, item: Item) -> bool {
    let page = placement::home(s, item).map(|home| home.page);
    matches!(page, Some(GRAPHICS | DISPLAY)) && model::timing(s, item) == Timing::Live
}

fn already(s: &State, item: Item, k: usize) -> bool {
    let left_to_the_game = own_rate(s, item).is_some_and(|i| model::wanted(s, i).is_none());
    !left_to_the_game && model::choices(s, item).is_some_and(|choices| choices.now == Some(k))
}

pub(super) fn choose(s: &mut State, item: Item, k: usize) -> bool {
    if item == Item::AchFilter {
        if k >= 4 {
            return false;
        }
        s.menu.note = None;
        s.menu.ach_filter = k as u8;
        return true;
    }
    if let Some(why) = model::reason(s, item).or_else(|| model::choice_reason(s, item, k)) {
        s.menu.note = Some(why);
        return false;
    }
    if already(s, item, k) {
        return true;
    }
    s.menu.undo = None;
    let done = put(s, item, choices::stored(item, k));
    if done && tunes(s, item) {
        measure(s);
    }
    done
}

pub(super) fn put(s: &mut State, item: Item, k: usize) -> bool {
    if item == Item::AchFilter {
        if k >= 4 {
            return false;
        }
        s.menu.ach_filter = k as u8;
        return true;
    }
    match item {
        Item::Perf => {
            if overlay::perf::visible() != (k == 1) {
                overlay::perf::toggle();
            }
        }
        Item::Measure => coroq_gpu::diag::session::set_from_menu(k == 1),
        Item::KeyContext => {
            s.menu.key_context = Context::ALL[k.min(Context::ALL.len() - 1)];
            s.menu.slot = 0;
        }
        Item::BodyWho => s.menu.body_who = k.min(1),
        Item::Body(at) => {
            let at = usize::from(at);
            return body(s, &[(at, k as i16 - crate::body_shape::BODY[at].limit)]);
        }
        Item::Fx(at) => {
            let at = usize::from(at);
            let value = crate::candyfx::ROWS[at].steps().get(k).copied();
            return value.is_some_and(|value| candyfx(s, &[(at, value)]));
        }
        Item::PadContext => s.menu.pad_context = PAD_CONTEXTS[k.min(PAD_CONTEXTS.len() - 1)],
        Item::Display => {
            if overlay::fullscreen() != (k == 1) {
                tracing::info!(fullscreen = k == 1, "display: the mode switched by the settings menu (its Display mode row)");
                if let Err(e) = overlay::toggle_fullscreen() {
                    tracing::warn!("settings: display mode not changed: {e}");
                    return false;
                }
            }
        }
        _ => {
            if let Some(change) = of(s, item, k) {
                return give(s, change);
            }
            return edit_profile(s, |p| {
                in_profile(p, item, k);
            });
        }
    }
    true
}

/// CandyBody's values, kept in a file of their own.
pub(super) fn body(s: &mut State, changes: &[(usize, i16)]) -> bool {
    use crate::body_shape;
    if let Err(e) = body_shape::change(s.menu.body_who, changes) {
        s.menu.note = Some(refused(body_shape::file(), &e));
        return false;
    }
    true
}

/// IndicaFX's, likewise.
fn candyfx(s: &mut State, changes: &[(usize, i16)]) -> bool {
    if let Err(e) = crate::candyfx::change(changes) {
        s.menu.note = Some(refused(crate::candyfx::file(), &e));
        return false;
    }
    true
}

pub(super) fn give(s: &mut State, change: Change) -> bool {
    let (held, picks) = change.picks.into_iter().partition(|&(i, _)| timing::heavy(s, i));
    hold(s, held);
    let change = Change { picks, fields: change.fields };
    write(s, change, "")
}

pub(super) fn hold(s: &mut State, picks: Vec<(usize, Pick)>) {
    for (i, to) in picks {
        if model::wanted(s, i) == to {
            continue;
        }
        let in_force = s.opts[i].wanted;
        s.menu.staged.put(i, to, in_force, Instant::now());
        quality_change::choice(&s.opts[i], to, if to == in_force { Stage::Cancelled } else { Stage::Held });
        let until = if s.menu.explicit { "until Apply, or until the menu closes" } else { "given 1.5 s after the last change" };
        tracing::info!("settings menu: {}={} held ({until})", s.opts[i].def.key, s.opts[i].text(to));
    }
}

pub(super) fn write(s: &mut State, change: Change, why: &str) -> bool {
    if change.is_empty() {
        return true;
    }
    let mut said: Vec<String> =
        change.picks.iter().map(|&(i, to)| format!("{}={}", s.opts[i].def.key, s.opts[i].text(to))).collect();
    said.extend(change.fields.iter().map(|(key, value)| format!("{key}={}", value.as_ref().unwrap_or(&Value::Null))));
    let written = edit(s, |opts, fields| {
        put_picks(opts, fields, &change.picks)?;
        change.fields.into_iter().try_for_each(|(path, value)| put_field(fields, &path, value))
    });
    if written {
        let why = if why.is_empty() { String::new() } else { format!(" ({why})") };
        tracing::info!("settings menu: {}{why}", said.join(", "));
    }
    written
}

fn put_picks(opts: &[Opt], fields: &mut Map<String, Value>, picks: &[(usize, Pick)]) -> io::Result<()> {
    for &(i, to) in picks {
        editor::put(fields, opts[i].def, to)?;
    }
    keep_sharpness(opts, fields, picks)
}

fn keep_sharpness(opts: &[Opt], fields: &mut Map<String, Value>, picks: &[(usize, Pick)]) -> io::Result<()> {
    let picked = |key: &str| picks.iter().copied().find(|&(i, _)| opts[i].def.key == key);
    let Some((i, Some(k))) = picked("upscaler") else { return Ok(()) };
    if picked("upscaler_sharpening").is_some() {
        return Ok(());
    }
    let Some(sharpening) = opts.iter().find(|o| o.def.key == "upscaler_sharpening") else { return Ok(()) };
    if let Some(kept) = editor::remembered_sharpen(fields, opts[i].def.choices[k].text) {
        let to = kept.and_then(|v| sharpening.def.choices.iter().position(|c| (c.value - v).abs() < 1e-6));
        editor::put(fields, sharpening.def, to)?;
    }
    Ok(())
}

pub(super) fn edit(s: &mut State, change: impl FnOnce(&[Opt], &mut Map<String, Value>) -> io::Result<()>) -> bool {
    let (mut before, mut after) = (Map::new(), Map::new());
    let written = editor::edit(&s.opts, |fields| {
        before.clone_from(fields);
        change(&s.opts, fields)?;
        after.clone_from(fields);
        Ok(())
    });
    if let Err(e) = written {
        s.menu.note = Some(refused(editor::path(), &e));
        return false;
    }
    let changed = graphics_live::changed(&editor::flat(&before), &editor::flat(&after));
    graphics::adopt(s, &after, &changed);
    kept_apart(s, editor::refused_file());
    true
}

pub(super) fn write_quietly(s: &mut State, fields: Vec<(String, Option<Value>)>) -> bool {
    edit(s, |_, file| fields.into_iter().try_for_each(|(path, value)| put_field(file, &path, value)))
}

pub(super) fn commit(s: &mut State, why: &str) -> bool {
    if !s.menu.staged.waiting() {
        return true;
    }
    let (picks, locked) = offered(s);
    let held = s.menu.staged.take();
    let given = write(s, Change { picks, fields: Vec::new() }, why);
    if given {
        measure(s);
        for (i, why) in locked {
            tracing::info!("settings menu: {} left as it was: {why}", s.opts[i].def.key);
            quality_change::choice(&s.opts[i], s.opts[i].wanted, Stage::Cancelled);
            s.menu.note = Some(tell("fg.why.generator", &[&model::label(s, Item::Setting(i)), &why]));
        }
    } else {
        s.menu.staged.restore(held);
    }
    given
}

pub(super) fn offered(s: &State) -> (Vec<(usize, Pick)>, Vec<(usize, String)>) {
    let (mut picks, mut locked) = (Vec::new(), Vec::new());
    for (i, to) in s.menu.staged.pending().filter(|&(i, to)| s.opts[i].wanted != to) {
        match model::fixed(s, Item::Setting(i)).or_else(|| model::locks::setting_choice(s, i, to?)) {
            Some(why) => locked.push((i, why)),
            None => picks.push((i, to)),
        }
    }
    (picks, locked)
}

pub(super) fn keep_for_next_start(s: &mut State) {
    let (picks, _) = offered(s);
    if picks.is_empty() || super::switched("COROQ_F10_KEEP_AT_END") == Some(false) {
        return;
    }
    s.menu.staged.take();
    let said: Vec<String> = picks.iter().map(|&(i, to)| format!("{}={}", s.opts[i].def.key, s.opts[i].text(to))).collect();
    match editor::edit(&s.opts, |fields| put_picks(&s.opts, fields, &picks)) {
        Ok(()) => tracing::info!("settings menu: {} (the game ends with the menu open)", said.join(", ")),
        Err(e) => tracing::warn!("settings menu: {} not kept: {} not written: {e}", said.join(", "), editor::path().display()),
    }
}

pub(super) fn discard(s: &mut State) {
    for (i, _) in s.menu.staged.take() {
        quality_change::choice(&s.opts[i], s.opts[i].wanted, Stage::Cancelled);
    }
}

pub(super) fn own_rate(s: &State, item: Item) -> Option<usize> {
    if let Item::Setting(i) = item { (s.opts[i].def.key == "frame_rate").then_some(i) } else { None }
}

pub(super) fn own(s: &mut State, i: usize) -> bool {
    if let Some(why) = model::reason(s, Item::Setting(i)) {
        s.menu.note = Some(why);
        return false;
    }
    s.menu.undo = None;
    let change = one(s, i, None);
    let done = give(s, change);
    if done {
        measure(s);
    }
    done
}

fn default_pick(s: &State, i: usize) -> Pick {
    let def = s.opts[i].def;
    if def.key == "frame_rate" { def.choices.iter().position(|c| c.text == "unlocked") } else { None }
}

fn default_of(s: &State, item: Item) -> Option<Change> {
    match item {
        Item::Setting(i) if matches!(s.opts[i].def.target, Target::OutputSize { .. }) => Some(size_put_back(i, None, None, None)),
        Item::Setting(i) => Some(one(s, i, default_pick(s, i))),
        Item::Language => Some(Change::field("language", json!(lang::Choice::System.name()))),
        Item::Console => of(s, item, usize::from(editor::startup().series_s())),
        Item::Aspect => of(s, item, 0),
        Item::RayTracing if card::tier() == Some(Tier::Intel) => of(s, item, 0),
        Item::Shape => {
            let editing = editor::shared();
            let word = |key: &str| editing.known()?.get(key)?.as_str();
            Some(Change { picks: Vec::new(), fields: own_shape(word(ASPECT), word("display.mode") == Some(Mode::Windowed.word())) })
        }
        _ => {
            let mut change = of(s, item, 0)?;
            change.picks.iter_mut().for_each(|(_, to)| *to = None);
            change.fields.iter_mut().for_each(|(_, value)| *value = None);
            if item == Item::Sharpening {
                let filter = match model::word(s, "upscaler") {
                    Some("dlss") => editor::DLSS_SHARPENER,
                    _ => "fsr_sharpener",
                };
                change.fields.push((filter.into(), None));
            }
            Some(change)
        }
    }
}

fn default_in(s: &State, item: Item, p: &mut Profile) -> bool {
    match item {
        Item::Bind(action) => {
            let context = placement::steering_context(s.menu.key_context, action);
            let base = p.base;
            p.layout_mut(context).reset_action_in(action, base, context);
        }
        Item::PadButton(button) => p.reset_pad_button(s.menu.pad_context, button),
        Item::CycleKey => p.cycle_key = Profile::default().cycle_key,
        Item::Hotkey => p.hotkey = Profile::default().hotkey,
        Item::Input(InputRow::Camera(kind)) => p.mouse.cameras[kind.index()] = None,
        Item::KeyLayout => layout(p, 0),
        _ => {
            let Some(k) = choices::choices_in(s, &Profile::default(), item).and_then(|c| c.now) else { return false };
            return in_profile(p, item, choices::stored(item, k));
        }
    }
    true
}

pub(super) fn reset(s: &mut State, items: &[Item]) -> bool {
    let free: Vec<Item> = items.iter().copied().filter(|&item| model::fixed(s, item).is_none()).collect();
    if let ([item], []) = (items, free.as_slice()) {
        s.menu.note = model::fixed(s, *item);
        return false;
    }
    s.menu.undo = None;
    let tuned = free.iter().any(|&item| tunes(s, item));
    let mut change = Change::default();
    let mut others = Vec::new();
    let mut parts = Vec::new();
    let mut looks = Vec::new();
    for item in free {
        match (item, default_of(s, item)) {
            (Item::Body(at), _) => parts.push((usize::from(at), 0)),
            (Item::Fx(at), _) => looks.push((usize::from(at), crate::candyfx::ROWS[usize::from(at)].default())),
            (Item::BodyWho | Item::BodyReset, _) => {}
            (_, Some(one)) => change.join(one),
            (Item::Display, _) => return choose(s, item, 1),
            (Item::KeyContext | Item::PadContext, _) if items.len() > 1 => {}
            (Item::Measure | Item::KeyContext | Item::PadContext, _) => return choose(s, item, 0),
            _ => others.push(item),
        }
    }
    let mut done = change.is_empty() || give(s, change);
    done &= parts.is_empty() || body(s, &parts);
    done &= looks.is_empty() || candyfx(s, &looks);
    let mut p = profile::current();
    if others.into_iter().filter(|&item| default_in(s, item, &mut p)).count() > 0 {
        done &= edit_profile(s, |now| *now = p);
    }
    if done && tuned {
        measure(s);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shape_the_picture_fit_stood_for_is_written_down() {
        let kept = shape_kept(false, Shape::Screen);
        assert_eq!(kept, Some(("display.shape".to_owned(), Some(json!("screen")))));
        assert_eq!(shape_kept(true, Shape::Screen), None);
        assert_eq!(shape_kept(false, Shape::Own), None);
    }

    #[test]
    fn an_object_left_null_takes_a_choice() {
        let empty = |name: &str| serde_json::Map::from_iter([(name.to_owned(), Value::Null)]);
        for (name, key) in [("display", "hdr"), ("audio", "volume"), ("title_settings", "gamma")] {
            let mut fields = empty(name);
            put_field(&mut fields, &format!("{name}.{key}"), Some(json!(7))).unwrap();
            assert_eq!(fields[name][key], json!(7), "{name}");
        }
        let mut fields = empty("display");
        editor::put_display(&mut fields, "mode", json!("windowed")).unwrap();
        assert_eq!(fields["display"], json!({ "mode": "windowed" }));
        for (option, word) in [("gamma", "15"), ("frame_rate", "40")] {
            let def = coroq_game::settings::PLAYER_OPTIONS.iter().find(|def| def.key == option).unwrap();
            let mut fields = empty("title_settings");
            editor::put(&mut fields, def, def.choices.iter().position(|choice| choice.text == word)).unwrap();
            assert_eq!(fields["title_settings"][option], json!(word), "{option}");
        }
        let mut fields = serde_json::Map::from_iter([("display".to_owned(), json!("a word"))]);
        assert!(editor::put_display(&mut fields, "mode", json!("windowed")).is_err());
        assert_eq!(fields["display"], json!("a word"));
    }

    #[test]
    fn key_layout_offers_indica_default_and_modern_stock_then_custom() {
        use crate::settings::bindings::Action;
        use crate::settings::menu::model::key_layout;
        use crate::settings::profile_text;
        let mut p = Profile::default();
        assert_eq!(key_layout(&p), Some(0), "fresh default is Indica");
        layout(&mut p, 1);
        assert_eq!(key_layout(&p), Some(1), "Modern");
        assert_eq!(p.keys.keys(Action::Walk), [0, 0], "Modern clears Walk");
        assert_eq!(p.keys.keys(Action::DpadDown), [0x28, 0]);
        assert_eq!(p.keys.keys(Action::LeftStickClick), [0xA0, 0]);
        assert_eq!(p.keys.keys(Action::RightStickClick), [b'C', 0x04]);
        assert_eq!(p.layout(Context::Vehicle).keys(Action::RightShoulder), [0x01, 0x06]);
        assert_eq!(p.layout(Context::Boat).keys(Action::RightShoulder), [0x01, 0x06]);
        assert!(p.mouse.enabled && p.on_foot.walk == 40);
        layout(&mut p, 0);
        assert_eq!(key_layout(&p), Some(0), "back to Indica");
        assert_eq!(p.keys.keys(Action::Walk), [0xA4, 0]);
        assert_eq!(p.keys.keys(Action::DpadDown), [0x28, b'Z']);
        assert_eq!(p.keys.keys(Action::LeftStickClick), [0xA0, 0x14]);
        assert_eq!(p.keys.keys(Action::RightStickClick), [b'C', 0x14]);
        assert_eq!(p.layout(Context::Vehicle).keys(Action::RightShoulder), [0x01, 0x51]);
        assert_eq!(p.layout(Context::Boat).keys(Action::RightShoulder), [0x01, 0x51]);
        let mut custom = p;
        custom.mouse.enabled = false;
        assert_eq!(key_layout(&custom), None, "mouse off is Custom");
        let mut custom = p;
        custom.on_foot.walk = 50;
        assert_eq!(key_layout(&custom), None, "custom walk speed is Custom");
        let mut custom = p;
        custom.keys.read_line("X", "G");
        assert_eq!(key_layout(&custom), None, "a changed action is Custom");
        let mut modern = Profile::default();
        layout(&mut modern, 1);
        let written = profile_text::write("", &modern);
        let again = profile_text::parse(&written);
        assert_eq!(key_layout(&again), Some(1), "Modern written and read back: {written}");
        let written = profile_text::write("", &Profile::default());
        let again = profile_text::parse(&written);
        assert_eq!(key_layout(&again), Some(0), "Indica default written and read back");
        let legacy_sparse = profile_text::parse("[keys]\nX = \"X\"\n\n[mouse]\nsensitivity = 2\n");
        assert_eq!(legacy_sparse.keys.keys(Action::DpadDown), [0x28, 0], "legacy sparse keeps stock Action baseline");
        assert_eq!(legacy_sparse.keys.keys(Action::LeftStickClick), [0xA0, 0]);
        assert_eq!(legacy_sparse.keys.keys(Action::Walk), [0, 0]);
        assert_eq!(legacy_sparse.layout(Context::Vehicle).keys(Action::RightShoulder), [0x01, 0x06]);
        assert_eq!(key_layout(&legacy_sparse), None, "legacy sparse custom overlay is Custom");
        let legacy_unrelated = profile_text::parse("[mouse]\nsensitivity = 2\n");
        assert_eq!(legacy_unrelated.keys.keys(Action::DpadDown), [0x28, 0]);
        assert_eq!(key_layout(&legacy_unrelated), None, "legacy overlay without explicit Modern signature is Custom");
        let pc_standard = profile_text::parse("[keys]\nlayout = \"pc\"\n");
        assert_eq!(pc_standard.base, Base::Pc, "PC standard files still parse for compatibility");
        assert_eq!(key_layout(&pc_standard), None, "PC standard is Custom, not a third layout choice");
        let explicit_modern = profile_text::parse(&written.replace("DpadDown = \"Down, Z\"", "DpadDown = \"Down\"")
            .replace("LS = \"LShift, CapsLock\"", "LS = \"LShift, \"")
            .replace("RS = \"C, CapsLock\"", "RS = \"C, Mouse3\"")
            .replace("Walk = \"LAlt, \"", "Walk = \", \"")
            .replace("RB = \"Mouse1, Q\"", "RB = \"Mouse1, Mouse5\""));
        assert_eq!(key_layout(&explicit_modern), Some(1), "explicit stock maps are Modern");
        let modern_again = profile_text::parse(&profile_text::write("", &explicit_modern));
        assert_eq!(key_layout(&modern_again), Some(1), "explicit Modern persists through a write");
        let stock_yaw = format!("{written}\n[keys.aircraft]\nYawLeft = \"A\"\nYawRight = \"D\"\nRollLeft = \"\"\n");
        assert_eq!(key_layout(&profile_text::parse(&stock_yaw)), Some(0), "stock-valued explicit aircraft extras are allowed");
        let bad_roll = format!("{written}\n[keys.aircraft]\nRollLeft = \"Numpad4\"\n");
        assert_eq!(key_layout(&profile_text::parse(&bad_roll)), None, "nonzero legacy RollLeft is Custom even if its key collides");
        let bad_yaw = format!("{written}\n[keys.aircraft]\nYawLeft = \"Q\"\n");
        assert_eq!(key_layout(&profile_text::parse(&bad_yaw)), None, "non-stock YawLeft is Custom");
        let zero_sprint = format!("{written}\n[keys]\nSprint = \"\"\n");
        assert_eq!(key_layout(&profile_text::parse(&zero_sprint)), Some(0), "zero legacy Sprint is allowed");
        let bad_sprint = format!("{written}\n[keys]\nSprint = \"LShift\"\n");
        assert_eq!(key_layout(&profile_text::parse(&bad_sprint)), None, "nonzero legacy Sprint is Custom even if its key collides");
        let old_033 = "# Indica Classic overlay written by 0.3.3\n[keys]\nDpadDown = \"Down, Z\"\nLS = \"LShift, CapsLock\"\nRS = \"C, CapsLock\"\nWalk = \"LAlt\"\n\n\
                       [keys.vehicle]\nRB = \"Mouse1, Q\"\n\n[keys.boat]\nRB = \"Mouse1, Q\"\n\n[on_foot]\nwalk_scale = 0.4\n\n[mouse]\nenabled = true\n";
        let old = profile_text::parse(old_033);
        assert_eq!(key_layout(&old), Some(0), "an existing 0.3.3 Indica Classic overlay stays Indica");
        assert_eq!(old.keys.keys(Action::Walk), [0xA4, 0]);
        let legacy_stock = "[mouse]\nsensitivity = 2\n";
        let before = profile_text::parse(legacy_stock);
        assert_eq!(key_layout(&before), None, "legacy stock sparse overlay is Custom without the preset signature");
        let (applied, text) = profile_text::edit(Some(legacy_stock), &before, |p| layout(p, 1));
        assert_eq!(key_layout(&applied), Some(1), "F10 choosing Modern on a legacy stock sparse overlay");
        assert_eq!(key_layout(&profile_text::parse(&text)), Some(1), "Modern persists through the file");
        assert!(text.contains("Walk = \", \"") && text.contains("RB = \"Mouse1, Mouse5\""), "{text}");
    }

    #[test]
    fn editing_a_legacy_sparse_overlay_keeps_f10_and_launcher_custom() {
        use crate::settings::menu::model::key_layout;
        use crate::settings::profile_text;
        let legacy = "[mouse]\nsensitivity = 2\n";
        let before = profile_text::parse(legacy);
        assert_eq!(key_layout(&before), None, "legacy sparse starts Custom");
        let (edited, text) = profile_text::edit(Some(legacy), &before, |p| p.mouse.read_line("sensitivity", "3"));
        assert_eq!(edited.mouse.sensitivity, 300);
        assert_eq!(key_layout(&edited), None, "F10 edit stays Custom");
        for marker in ["DpadDown = ", "LS = ", "RS = ", "Walk = ", "[keys.vehicle]", "[keys.boat]", "RB = "] {
            assert!(!text.contains(marker), "edited legacy overlay must not inject {marker}: {text}");
        }
        let reloaded = profile_text::parse(&text);
        assert_eq!(key_layout(&reloaded), None, "reloaded legacy sparse edit stays Custom (F10/launcher agree): {text}");
        assert_eq!(reloaded.mouse, edited.mouse);
        assert_eq!(reloaded.keys, Bindings::action());
        let mut indica = before;
        layout(&mut indica, 0);
        let indica_text = profile_text::write("", &indica);
        assert!(indica_text.contains("DpadDown = \"Down, Z\"") && indica_text.contains("Walk = \"LAlt, \""));
        assert_eq!(key_layout(&profile_text::parse(&indica_text)), Some(0), "Indica apply over legacy persists");
        let mut modern = before;
        layout(&mut modern, 1);
        let modern_text = profile_text::write("", &modern);
        assert!(modern_text.contains("Walk = \", \"") && modern_text.contains("RB = \"Mouse1, Mouse5\""));
        assert_eq!(key_layout(&profile_text::parse(&modern_text)), Some(1), "Modern apply over legacy persists");
    }

    #[test]
    fn a_key_layout_picked_is_the_one_shown_and_a_reset_stays_with_the_layout_of_the_file() {
        use super::super::super::bindings::Action;
        use crate::settings::profile_text;
        let s = super::super::tests::menu();
        let mut p = Profile::default();
        let shown = |p: &Profile| {
            let layouts = choices::choices_in(&s, p, Item::KeyLayout).unwrap();
            assert_eq!(layouts.names.len(), 2);
            assert_eq!(layouts.names, [model::tr("menu.keys.layout.classic"), model::tr("menu.keys.layout.action")]);
            (layouts.now, layouts.value().to_owned())
        };
        assert_eq!(shown(&p), (Some(0), model::tr("menu.keys.layout.classic")));
        for (k, name) in [(1, "action"), (0, "classic"), (1, "action")] {
            p.mouse.enabled = false;
            assert!(in_profile(&mut p, Item::KeyLayout, k));
            assert_eq!(shown(&p), (Some(k), model::tr(&format!("menu.keys.layout.{name}"))));
            assert!(p.mouse.enabled, "{name}");
        }
        assert!(p.keys.read_line("A", "T"));
        assert_eq!(shown(&p), (None, model::tr("menu.keys.layout.custom")));
        assert!(default_in(&s, Item::Bind(Action::A), &mut p));
        assert_eq!((p.keys.keys(Action::A), shown(&p).0), ([0x0D, 0x20], Some(1)));
        assert!(p.keys.read_line("A", "T"));
        assert!(default_in(&s, Item::KeyLayout, &mut p));
        assert_eq!((shown(&p).0, p.base), (Some(0), Base::Action));
        let mut pc = profile_text::parse("[keys]\nlayout = \"pc\"\n");
        assert_eq!(pc.base, Base::Pc);
        assert_eq!(shown(&pc), (None, model::tr("menu.keys.layout.custom")));
        assert!(default_in(&s, Item::KeyLayout, &mut pc));
        assert_eq!((shown(&pc).0, pc.base), (Some(0), Base::Action));
        let mut unknown = profile_text::parse("[keys]\nlayout = \"other\"\n");
        assert_eq!(unknown.base, Base::Unknown);
        assert_eq!(shown(&unknown), (None, model::tr("menu.keys.layout.unknown")));
        assert!(default_in(&s, Item::KeyLayout, &mut unknown));
        assert_eq!((shown(&unknown).0, unknown.base), (Some(0), Base::Action));
    }

    #[test]
    fn a_shape_reset_is_the_one_of_a_first_start() {
        for windowed in [false, true] {
            let mode = if windowed { "windowed" } else { "borderless" };
            let first = Shape::of_config(&graphics::display(json!({ "mode": mode }).as_object().unwrap().clone()));
            for aspect in [None, Some("wide"), Some("pillarbox"), Some("screen"), Some("stretch")] {
                let mut kept = serde_json::Map::from_iter([("mode".to_owned(), json!(mode)), ("shape".to_owned(), json!("21:9"))]);
                kept.extend(aspect.map(|word| ("aspect".to_owned(), json!(word))));
                for (key, value) in own_shape(aspect, windowed) {
                    let key = key.trim_start_matches("display.");
                    match value {
                        Some(value) => kept.insert(key.to_owned(), value),
                        None => kept.remove(key),
                    };
                }
                assert_eq!(Shape::of_config(&graphics::display(kept)), first, "{mode} {aspect:?}");
            }
        }
    }
}
