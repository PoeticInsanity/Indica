// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use std::sync::LazyLock;

use super::super::switched;
use super::sizes::{self, Size};
use super::{Item, card, input_rows, key_layout, launch, number, option, pad_menu_name, sharpening, size_words, tell, tr, wanted};
use crate::{body_shape, candyfx, framewarp};
use crate::modules::input::gameinput::{kbm_ignore, mouse};
use crate::modules::media::{
    audio::{self, Latency},
    audio_endpoint::{self, Channels},
    session,
};
use crate::modules::system::{
    lifecycle::awake,
    placement::{self as cores, PlacementMode},
    priority,
};
use crate::settings::padmap::PAD_CONTEXTS;
use crate::settings::profile_text::{BENCH_PLACES, MenuOpen, MouseSettings, PadEffectSettings, PromptStyle, VehicleCamera, alert_mode};
use crate::settings::switches::{self, EXTRA_IMAGE_STEPS, FOR_RECONSTRUCTION, SWITCHES, UNLOCKER_VERSION};
use crate::settings::{Opt, State, bindings, editor, frame_rate_20_offered, lang, profile, withdrawn};
use coroq_game::settings::{Target, unpack_size};
use coroq_gpu::memory::{card_budget::limits, pager::texture_budget};
use coroq_gpu::overlay::{self, advisor};
use coroq_gpu::platform::processors::{Background, background_forced};
use coroq_gpu::presentation::{
    antilag, color_filter,
    display::{self, Aspect, Shape, WideUi},
    framegen::{automatic, unlocker},
    hdr,
    low_latency::Row,
    upscale::{regeneration, rr},
};
use coroq_gpu::submission::frame;
use coroq_gpu::textures::{
    anisotropy::{self, Level},
    sharpness,
};

pub(in crate::settings::menu) const CHANNELS: [Channels; 4] =
    [Channels::Auto, Channels::Stereo, Channels::Surround51, Channels::Surround71];
pub(in crate::settings::menu) const LATENCIES: [Latency; 3] = [Latency::Auto, Latency::Low, Latency::Safe];
const OPACITY_STEP: u8 = 5;
pub(in crate::settings::menu) const VOLUME_STEP: u8 = 5;
pub(in crate::settings::menu) const PANEL_SCALES: [u8; 7] = [50, 75, 100, 125, 150, 175, 200];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::settings::menu) enum Look {
    Switch,
    Segments,
    Steps,
    Levels,
    Slider,
    List,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::settings::menu) struct Choices {
    pub names: Vec<String>,
    pub now: Option<usize>,
    pub other: String,
    pub look: Look,
    pub gauge: Option<(usize, usize)>,
}

fn nothing(name: &str) -> bool {
    name == "0" || ["off", "menu.hint.default"].iter().any(|key| name == tr(key))
}

impl Choices {
    fn new(names: Vec<String>, now: Option<usize>, look: Look) -> Choices {
        let now = now.filter(|&k| k < names.len());
        let gauge = (look == Look::Levels).then(|| {
            let empty = usize::from(names.first().is_some_and(|name| nothing(name)));
            (now.map_or(0, |k| k + 1 - empty), names.len() - empty)
        });
        Choices { names, now, other: String::new(), look, gauge: gauge.filter(|&(_, all)| all > 1) }
    }

    pub(super) fn or(mut self, other: impl FnOnce() -> String) -> Choices {
        if self.now.is_none() {
            self.other = other();
        }
        self
    }

    pub(in crate::settings::menu) fn value(&self) -> &str {
        self.now.map_or(&self.other, |k| &self.names[k])
    }
}

pub(super) fn switch(on: bool) -> Choices {
    Choices::new(vec![tr("off"), tr("on")], Some(usize::from(on)), Look::Switch)
}

pub(super) fn listed(names: Vec<String>, now: Option<usize>, look: Look) -> Choices {
    Choices::new(names, now, look)
}

fn keyed<'a>(keys: impl IntoIterator<Item = &'a str>, now: usize, look: Look) -> Choices {
    Choices::new(keys.into_iter().map(tr).collect(), Some(now), look)
}

pub(in crate::settings::menu) fn percent(share: impl std::fmt::Display) -> String {
    tell("panel.percent", &[&share.to_string()])
}

pub(super) fn percents<T: Copy + PartialEq + std::fmt::Display>(steps: &[T], now: T, look: Look) -> Choices {
    Choices::new(steps.iter().map(percent).collect(), steps.iter().position(|&v| v == now), look).or(|| percent(now))
}

pub(super) fn times(percent: u16) -> String {
    format!("{}\u{d7}", number(&format!("{}", f32::from(percent) / 100.)))
}

pub(super) fn factors(steps: &[u16], now: u16, look: Look) -> Choices {
    Choices::new(steps.iter().map(|&v| times(v)).collect(), steps.iter().position(|&v| v == now), look).or(|| times(now))
}

fn fields(all: &[u32], now: u32) -> Choices {
    let name = |degrees: u32| if degrees == 0 { tr("menu.hint.default") } else { format!("{degrees}\u{b0}") };
    Choices::new(all.iter().map(|&d| name(d)).collect(), all.iter().position(|&d| d == now), Look::Levels).or(|| name(now))
}

pub(super) fn nits(value: f64) -> String {
    tell("menu.hdr.nits", &[&number(&value.to_string())])
}

pub(in crate::settings::menu) fn fps(rate: &str) -> String {
    tell("menu.background_cap.fps", &[rate])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::settings::menu) enum Entry {
    Choice(usize),
    Maker,
    UltraQuality,
    Size(Size),
}

pub(in crate::settings::menu) const ULTRA_QUALITY: &str = "77%";

pub(in crate::settings::menu) fn ultra_quality_offered() -> bool {
    std::env::var("COROQ_SCALE_ULTRAQ").as_deref() != Ok("0")
}

fn rank(o: &Opt, k: usize) -> f64 {
    let c = &o.def.choices[k];
    match o.def.target {
        Target::OutputSize { .. } => {
            let (w, h) = unpack_size(c.value);
            f64::from(w) * f64::from(h)
        }
        Target::UpscalerScale if c.value <= 0.0 => f64::INFINITY,
        Target::TextureDetail => -c.value,
        _ => match c.text.split_once('/').map(|(a, b)| (a.parse::<f64>(), b.parse::<f64>())) {
            Some((Ok(a), Ok(b))) if b > 0.0 => a / b,
            _ => c.value,
        },
    }
}

pub(in crate::settings::menu) fn entries(o: &Opt) -> Vec<Entry> {
    entries_with(o, frame_rate_20_offered(), ultra_quality_offered())
}

fn entries_with(o: &Opt, twenty: bool, ultra: bool) -> Vec<Entry> {
    let mut order: Vec<usize> =
        (0..o.def.choices.len()).filter(|&k| !withdrawn(o.def, o.def.choices[k].value, twenty)).collect();
    order.sort_by(|&a, &b| rank(o, a).total_cmp(&rank(o, b)));
    let mut entries: Vec<Entry> = order.into_iter().map(Entry::Choice).collect();
    if ultra
        && o.def.target == Target::UpscalerScale
        && let Some(at) = entries.iter().position(|entry| matches!(entry, Entry::Choice(k) if o.def.choices[*k].text == "dlaa"))
    {
        entries.insert(at, Entry::UltraQuality);
    }
    entries
}

pub(in crate::settings::menu) fn in_force(s: &State, i: usize) -> Option<usize> {
    let o = &s.opts[i];
    if let Some((_, value)) = &o.env {
        return o.def.choices.iter().position(|c| (c.value - value).abs() < 1e-4);
    }
    if card::latency_off(s, i) {
        return o.def.choices.iter().position(|c| c.value == 0.0);
    }
    wanted(s, i).or_else(|| own(o))
}

pub(in crate::settings::menu) fn own(o: &Opt) -> Option<usize> {
    let word = match o.def.target {
        Target::Upscaler => card::own_upscaler(),
        target => crate::settings::advised::left_alone(target),
    };
    if let Some(word) = word {
        return o.def.choices.iter().position(|c| c.text == word);
    }
    let own = o.title?;
    o.def.choices.iter().position(|c| (c.value - own).abs() < 1e-4)
}

fn shown(s: &State, i: usize) -> Option<usize> {
    let def = s.opts[i].def;
    in_force(s, i).or_else(|| {
        let word = (def.target == Target::FrameGenerator).then(|| card::own_generator(s)).flatten()?;
        def.choices.iter().position(|c| c.text == word)
    })
}

pub(in crate::settings::menu) fn ultra_quality(s: &State) -> bool {
    let (Some(mode), Some(scale)) = (option(s, "upscaler_mode"), option(s, "render_scale")) else {
        return false;
    };
    let text = |i: usize| in_force(s, i).map(|k| s.opts[i].def.choices[k].text);
    ultra_quality_offered() && text(mode) == Some("custom") && text(scale) == Some(ULTRA_QUALITY)
}

pub(in crate::settings::menu) fn name(s: &State, i: usize, entry: Entry) -> String {
    match entry {
        Entry::Maker => card::latency_row().map_or_else(String::new, |row| tr(row.label_key())),
        Entry::Choice(k) if beside(&s.opts[i]).is_some() && s.opts[i].def.choices[k].value != 0.0 => "Indica".into(),
        Entry::UltraQuality => tr("choice.ultra_quality"),
        Entry::Size(size) if display::next_monitor() == Some(size.pixels) => tell("menu.size.native", &[&size_words(size.pixels)]),
        Entry::Size(size) => size_words(size.pixels),
        Entry::Choice(k) => choice_name(s, s.opts[i].def.key, s.opts[i].def.choices[k].text),
    }
}

pub(in crate::settings::menu) fn choice_name(s: &State, key: &str, text: &str) -> String {
    match key {
        "frame_rate" if text.parse::<u32>().is_ok() => fps(text),
        "resolution" => text.replace('x', " \u{d7} "),
        "hdr_peak_brightness" => tell("menu.hdr.nits", &[text]),
        "upscaler_mode" if text == "dlaa" && !super::dlss_chosen(s) => tr("choice.native_aa"),
        _ => word_of(text),
    }
}

pub(in crate::settings::menu) fn word_of(text: &str) -> String {
    match text {
        "off" | "on" => tr(text),
        "dynamic" => tr("fg.dynamic"),
        "dlss" | "fsr" => text.to_uppercase(),
        "xess" => "XeSS".into(),
        _ if let Some(times) = multiplier_word(text) => times,
        _ if let Some(share) = text.strip_suffix('%') => percent(share),
        _ if text.parse::<f64>().is_ok() => number(text),
        _ => {
            let word = tr(&format!("choice.{}", text.replace(' ', "_")));
            if word.is_empty() { text.into() } else { word }
        }
    }
}

pub(super) fn multiplier_word(text: &str) -> Option<String> {
    let n = text.strip_suffix('x')?;
    (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then(|| format!("\u{d7}{n}"))
}

const SEGMENTS: [&str; 6] = [
    "upscaler",
    "taa",
    "frame_generator",
    "reflex",
    "decoration_resolution_shift",
    "sync_interval",
];

pub(in crate::settings) const SLIDERS: [&str; 5] =
    ["render_scale", "gamma", "hdr_peak_brightness", "hdr_black_level", "hdr_brightness"];

static LISTS: LazyLock<bool> = LazyLock::new(|| {
    let on = switched("COROQ_F10_LISTS") != Some(false);
    tracing::info!(on, "settings menu: choices between names open as a list (COROQ_F10_LISTS, =0 arrows only)");
    on
});

pub(super) fn list_or(arrows: Look) -> Look {
    if *LISTS { Look::List } else { arrows }
}

pub(in crate::settings::menu) fn listed_when_squeezed() -> bool {
    *LISTS
}

fn beside(o: &Opt) -> Option<Row> {
    (o.def.target == Target::Reflex).then(card::latency_beside).flatten()
}

fn latency(s: &State, i: usize, k: usize) -> Entry {
    let o = &s.opts[i];
    match beside(o) {
        Some(row) if card::latency_on(s, i) && card::latency_by_maker(s, row) => Entry::Maker,
        Some(_) if card::latency_on(s, i) => Entry::Choice(o.def.choices.iter().position(|c| c.value == 1.0).unwrap_or(k)),
        _ => Entry::Choice(k),
    }
}

fn look(o: &Opt) -> Look {
    let key = o.def.key;
    if o.def.choices.len() == 2 && o.def.choices.iter().all(|c| matches!(c.text, "off" | "on")) {
        Look::Switch
    } else if beside(o).is_some() {
        list_or(Look::Steps)
    } else if SEGMENTS.contains(&key) {
        Look::Segments
    } else if SLIDERS.contains(&key) {
        Look::Slider
    } else if key == "resolution" {
        Look::List
    } else if o.def.target == Target::UpscalerScale {
        list_or(Look::Levels)
    } else {
        Look::Levels
    }
}

fn sized(o: &Opt) -> bool {
    matches!(o.def.target, Target::OutputSize { .. }) && o.env.is_none()
}

pub(in crate::settings::menu) fn offered(s: &State, i: usize) -> Vec<Entry> {
    if sized(&s.opts[i]) {
        return sizes::sizes(s, i).all.into_iter().map(Entry::Size).collect();
    }
    let mut all = entries(&s.opts[i]);
    if beside(&s.opts[i]).is_some() {
        all.truncate(2);
        all.push(Entry::Maker);
    } else if look(&s.opts[i]) == Look::Segments {
        let now = shown(s, i).map(Entry::Choice);
        all.retain(|&entry| Some(entry) == now || super::locks::entry_reason(s, i, entry).is_none());
    }
    all
}

fn parts_of(s: &State, i: usize, all: &[Entry], now: Option<usize>) -> (usize, usize) {
    let share = |entry: &Entry| match *entry {
        Entry::UltraQuality => 0.77,
        Entry::Choice(k) => s.opts[i].def.choices[k].value,
        Entry::Size(_) | Entry::Maker => 0.,
    };
    let modes: Vec<f64> = all.iter().map(share).filter(|&share| share > 0.).collect();
    let lit = now.map_or(0, |at| match share(&all[at]) {
        own if own > 0. => at + 1,
        _ => {
            let scale = option(s, "render_scale").and_then(|i| in_force(s, i).map(|k| s.opts[i].def.choices[k].value));
            scale.map_or(0, |scale| modes.iter().filter(|&&mode| mode <= scale + 1e-3).count())
        }
    });
    (lit, modes.len())
}

fn setting(s: &State, i: usize) -> Choices {
    let o = &s.opts[i];
    let all = offered(s, i);
    let ultra = o.def.target == Target::UpscalerScale && ultra_quality(s);
    let entry = match shown(s, i) {
        _ if ultra => Some(Entry::UltraQuality),
        _ if sized(o) => Some(Entry::Size(sizes::sizes(s, i).now)),
        now => now.map(|k| latency(s, i, k)),
    };
    let now = entry.and_then(|entry| all.iter().position(|&e| e == entry));
    let mut choices = Choices::new(all.iter().map(|&entry| name(s, i, entry)).collect(), now, look(o));
    if o.def.target == Target::UpscalerScale {
        choices.gauge = Some(parts_of(s, i, &all, now));
    }
    choices.or(|| match (&o.env, entry) {
        (Some((text, _)), _) => text.clone(),
        (None, Some(entry)) => name(s, i, entry),
        (None, None) => match (o.def.target, o.title) {
            _ if o.def.key == "frame_rate" => tr("menu.rate.own"),
            (_, Some(own)) if in_figures(o) => choice_name(s, o.def.key, &o.number(own)),
            _ => tr("menu.hint.default"),
        },
    })
}

fn in_figures(o: &Opt) -> bool {
    o.def.choices.iter().any(|c| c.text.starts_with(|first: char| first == '-' || first.is_ascii_digit()))
}

fn together(s: &State, at: usize) -> Choices {
    let levels = &super::placement::table().together[at].levels;
    let now = levels
        .iter()
        .position(|level| !level.values.is_empty() && level.values.iter().all(|&(i, k)| in_force(s, i) == Some(k)));
    let members = || super::timing::members(at as u8);
    let untouched = members().all(|i| wanted(s, i).is_none() && s.opts[i].env.is_none());
    let left_to_the_game = untouched && members().any(|i| s.opts[i].title.is_none());
    Choices::new(levels.iter().map(|level| word_of(level.word)).collect(), now, Look::Levels)
        .or(|| tr(if left_to_the_game { "menu.hint.default" } else { "menu.mixed" }))
}

pub(in crate::settings::menu) fn around(s: &State, at: u8) -> (usize, usize) {
    let levels = &super::placement::table().together[usize::from(at)].levels;
    let known = super::timing::members(at).all(|i| in_force(s, i).is_some());
    let below = levels.iter().rposition(|level| known && level.values.iter().all(|&(i, k)| in_force(s, i) >= Some(k)));
    let above = levels.iter().position(|level| level.values.iter().all(|&(i, k)| in_force(s, i) <= Some(k)));
    (below.map_or(0, |level| level + 1), above.unwrap_or(levels.len()))
}

fn switch_name(key: &str, word: &str) -> String {
    let own = tr(&format!("menu.sw.{key}.{word}"));
    if !own.is_empty() {
        return own;
    }
    let count = tr(&format!("menu.sw.{key}.count"));
    if !count.is_empty() && word.parse::<u32>().is_ok() {
        return crate::settings::locale::format(&count, &[word]);
    }
    match word {
        "on" | "off" => tr(word),
        "auto" => tr("menu.sw.auto"),
        "default" => tr("menu.hint.default"),
        w if w.parse::<u32>().is_ok() => tell("menu.sw.mb", &[w]),
        w => w.to_owned(),
    }
}

pub(in crate::settings::menu) fn on_word(at: usize) -> Option<usize> {
    let words = SWITCHES[at].words;
    (words.len() == 2 && words.contains(&"off")).then(|| words.iter().position(|&w| w == "on")).flatten()
}

pub(super) fn own_file_alone(item: Item) -> bool {
    matches!(item, Item::Switch(at) if SWITCHES[usize::from(at)].key == UNLOCKER_VERSION) && card::multiplies_by_itself()
}

fn switch_row(s: &State, at: usize) -> Choices {
    let picked = usize::from(launch(s).switches[at]);
    if let Some(on) = on_word(at) {
        return switch(picked == on);
    }
    let sw = &SWITCHES[at];
    let own_too = |words: &[&str]| words[picked] == unlocker::OWN || card::own_unlocker().is_some();
    let words = match sw.words {
        [listed @ .., unlocker::OWN] if !own_too(sw.words) => listed,
        all => all,
    };
    if own_file_alone(Item::Switch(at as u8)) {
        let own = words.contains(&unlocker::OWN).then(|| switch_name(sw.key, unlocker::OWN));
        let names = std::iter::once(switch_name(sw.key, sw.words[0])).chain(own).collect();
        return Choices::new(names, Some(usize::from(sw.words[picked] == unlocker::OWN)), list_or(Look::Steps));
    }
    let look = match sw.key {
        "tree_distance" => Look::Levels,
        "fsr_version" | "rr_model" | "rt_tuning" | "truekeys" | FOR_RECONSTRUCTION | UNLOCKER_VERSION | EXTRA_IMAGE_STEPS => {
            list_or(Look::Steps)
        }
        _ if sw.words.len() <= 3 => Look::Segments,
        _ => Look::Steps,
    };
    Choices::new(words.iter().map(|word| switch_name(sw.key, word)).collect(), Some(picked), look)
}

fn hdr_peak(screen: hdr::ScreenHdr) -> Choices {
    let own = if let hdr::ScreenHdr::On(peak) = screen { Some(peak) } else { None };
    let name = |peak: u32| match (peak, own) {
        (0, Some(own)) => format!("{} ({})", tr("menu.hdr_peak.screen"), nits(f64::from(own.round().max(0.)))),
        (0, None) => tr("menu.hdr_peak.screen"),
        (n, _) => nits(f64::from(n)),
    };
    let now = hdr::peak_forced().unwrap_or_else(hdr::next_peak);
    Choices::new(hdr::PEAKS.iter().map(|&n| name(n)).collect(), hdr::PEAKS.iter().position(|&n| n == now), Look::Steps)
        .or(|| name(now))
}

fn filter_steps(now: u32) -> Choices {
    let name = |percent: u32| if percent == 0 { tr("off") } else { self::percent(percent) };
    let steps = color_filter::PERCENTS;
    Choices::new(steps.iter().map(|&p| name(p)).collect(), steps.iter().position(|&p| p == now), Look::Levels).or(|| name(now))
}

fn hdr_paper() -> Choices {
    let now = hdr::paper_forced().unwrap_or_else(hdr::next_paper);
    let whites = hdr::PAPER_WHITES;
    Choices::new(whites.iter().map(|&n| nits(f64::from(n))).collect(), whites.iter().position(|&n| n == now), Look::Levels)
        .or(|| nits(f64::from(now)))
}

fn hdr_black() -> Choices {
    let name = |units: u32| match units {
        0 => tr("menu.hdr_peak.screen"),
        n => nits(f64::from(n) / f64::from(hdr::BLACK_UNIT)),
    };
    let now = hdr::next_black();
    Choices::new(hdr::BLACKS.iter().map(|&n| name(n)).collect(), hdr::BLACKS.iter().position(|&n| n == now), Look::Steps)
        .or(|| name(now))
}

pub(in crate::settings::menu) fn opacity_steps(now: u8) -> Vec<u8> {
    let mut steps: Vec<u8> =
        (0..=100 / OPACITY_STEP).map(|k| k * OPACITY_STEP).filter(|&v| profile::opacity_percent(i32::from(v)) == v).collect();
    steps.extend([profile::Profile::default().opacity, now]);
    steps.sort_unstable();
    steps.dedup();
    steps
}

pub(in crate::settings::menu) fn vram_limits(saved: u64) -> Vec<u64> {
    let mut steps = limits::menu_steps();
    if let Err(at) = steps.binary_search(&saved) {
        steps.insert(at, saved);
    }
    steps
}

fn sound_devices() -> Choices {
    let outputs = session::outputs();
    let mut names = vec![tr("audio.default")];
    names.extend(outputs.iter().map(|(id, name)| if name.is_empty() { id.clone() } else { name.clone() }));
    let Some((id, name)) = audio_endpoint::chosen() else {
        return Choices::new(names, Some(0), Look::List);
    };
    let at = outputs.iter().position(|(own, _)| own.eq_ignore_ascii_case(&id)).map(|at| at + 1);
    Choices::new(names, at, Look::List).or(|| tell("audio.unplugged", &[name.as_deref().unwrap_or(&id)]))
}

pub(in crate::settings::menu) fn choices(s: &State, item: Item) -> Option<Choices> {
    choices_in(s, &profile::current(), item)
}

fn words_of(item: Item) -> Vec<&'static str> {
    match item {
        Item::Hdr => hdr::Mode::ALL.map(hdr::Mode::word).to_vec(),
        Item::AliasShare => editor::ALIAS_SHARES.to_vec(),
        Item::Ecores => editor::ECORES.to_vec(),
        Item::Alerts => advisor::Mode::ALL.map(advisor::Mode::word).to_vec(),
        Item::PadMenu => MenuOpen::ALL.map(MenuOpen::word).to_vec(),
        Item::Switch(at) if on_word(usize::from(at)).is_none() => SWITCHES[usize::from(at)].words.to_vec(),
        _ => Vec::new(),
    }
}

fn figure(item: Item, word: &str) -> Option<f64> {
    let figure = word.trim_end_matches('%').parse().ok()?;
    let has_a_name = |at: u8| !tr(&format!("menu.sw.{}.{word}", SWITCHES[usize::from(at)].key)).is_empty();
    (!matches!(item, Item::Switch(at) if has_a_name(at))).then_some(figure)
}

fn rising(item: Item) -> Vec<usize> {
    let words = words_of(item);
    let mut order: Vec<usize> = (0..words.len()).collect();
    if words.first() == Some(&"off") {
        return order;
    }
    if let Some(figures) = words.iter().map(|word| figure(item, word)).collect::<Option<Vec<f64>>>() {
        order.sort_by(|&a, &b| figures[a].total_cmp(&figures[b]));
        return order;
    }
    let plain = words.len() == 3 && ["off", "on", "auto"].iter().all(|word| words.contains(word));
    order.sort_by_key(|&k| match words[k] {
        "off" => 0,
        "auto" if plain => 2,
        _ => 1,
    });
    order
}

pub(in crate::settings::menu) fn stored(item: Item, k: usize) -> usize {
    if own_file_alone(item) && k > 0 {
        return words_of(item).len() - 1;
    }
    rising(item).get(k).copied().unwrap_or(k)
}

pub(in crate::settings::menu) fn choices_in(s: &State, p: &profile::Profile, item: Item) -> Option<Choices> {
    if item == Item::AchFilter {
        return Some(super::super::achievements::filter_choices(s));
    }
    let own = as_stored(s, p, item)?;
    let order = rising(item);
    if order.len() != own.names.len() {
        return Some(own);
    }
    let now = own.now.and_then(|k| order.iter().position(|&o| o == k));
    let names = order.iter().map(|&k| own.names[k].clone()).collect();
    Some(Choices { names, now, ..own })
}

fn as_stored(s: &State, p: &profile::Profile, item: Item) -> Option<Choices> {
    let l = launch(s);
    Some(match item {
        Item::Setting(i) => setting(s, i),
        Item::Together(at) => together(s, usize::from(at)),
        Item::Sharpening => sharpening::choices(s),
        Item::Display => {
            keyed(["panel.windowed", "panel.fullscreen"], usize::from(overlay::fullscreen() || card::preview()), Look::Segments)
        }
        Item::Tearing => switch(display::tearing::next()),
        Item::Aspect => {
            keyed(["panel.aspects.1", "panel.aspects.2"], usize::from(display::aspect() == Aspect::Stretch), Look::Segments)
        }
        Item::Shape => {
            let names = Shape::ALL.iter().map(|&shape| tr(super::words::shape_key(shape))).collect();
            Choices::new(names, Some(display::next_shape().index()), Look::Segments)
        }
        Item::WideUi => {
            let names = WideUi::ALL.iter().map(|&way| tr(super::words::wide_ui_key(way))).collect();
            Choices::new(names, Some(display::next_wide_ui().index()), Look::Segments)
        }
        Item::Hdr => {
            let mode = super::visible::hdr_shown();
            let names = hdr::Mode::ALL.iter().map(|&m| tr(super::words::hdr_mode_key(m))).collect();
            Choices::new(names, Some(mode.index()), Look::Segments)
        }
        Item::ColorFilter => filter_steps(color_filter::shown()),
        Item::HdrLook => {
            keyed(["menu.hdr_look.original", "menu.hdr_look.soft", "menu.hdr_look.contrast"], hdr::look_shown().index(), list_or(Look::Steps))
        }
        Item::HdrPeak => hdr_peak(hdr::screen_hdr()),
        Item::HdrPaper => hdr_paper(),
        Item::HdrBlack => hdr_black(),
        Item::Console => keyed(["panel.consoles.0", "panel.consoles.1"], usize::from(l.series_s()), Look::Segments),
        Item::DlssModel => {
            let names = editor::PRESETS
                .iter()
                .map(|&preset| match preset {
                    "default" => tr("menu.hint.default"),
                    "recommended" => tr("menu.dlss_preset.recommended"),
                    letter => letter.to_uppercase(),
                })
                .collect();
            Choices::new(names, Some(l.preset), list_or(Look::Steps))
        }
        Item::Vram => {
            let steps = vram_limits(l.limit);
            let now = steps.iter().position(|&mib| mib == l.limit);
            Choices::new(steps.into_iter().map(card::limit_name).collect(), now, Look::Steps)
        }
        Item::AliasShare => keyed(["menu.sw.auto", "on", "off"], l.alias_share, Look::Segments),
        Item::TextureBudget => {
            let words = texture_budget::WORDS;
            let mode = texture_budget::forced().unwrap_or(l.texture_budget);
            let names = words.iter().map(|word| tr(&format!("texture_budget.{word}"))).collect();
            Choices::new(names, words.iter().position(|&word| word == mode.word()), Look::Segments)
        }
        Item::Anisotropy => {
            let name = |level: &Level| match level {
                Level::Auto => tr("menu.anisotropy.auto"),
                _ => format!("{}\u{d7}", level.taps()),
            };
            Choices::new(Level::ALL.iter().map(name).collect(), Some(anisotropy::wanted().index()), Look::Segments)
        }
        Item::TextureSharpness => {
            let names = ["off", "menu.texture_sharpness.soft", "menu.texture_sharpness.sharp"];
            keyed(names, sharpness::wanted().index(), Look::Segments)
        }
        Item::RayTracing => switch(!l.rt_off),
        Item::RtOffLight => switch(!l.light_off),
        Item::ScreenEffect(at) => switch(!l.effects_off[usize::from(at)]),
        Item::FgAuto => switch(automatic::on()),
        Item::CapFrames => {
            let rendered = !frame::displayed_cap_enabled();
            keyed(["menu.cap_frames.displayed", "menu.cap_frames.rendered"], usize::from(rendered), Look::Segments)
        }
        Item::DlssRr if regeneration::provider().is_some() => switch(regeneration::asked()),
        Item::DlssRr => switch(rr::forced().unwrap_or_else(rr::setting)),
        Item::AntiLag => switch(antilag::asked() && !antilag::state().is_some_and(|state| state.locked())),
        Item::FrameWarp => switch(framewarp::setting()),
        Item::FrameWarpReach => {
            let name = |tenths: u32| format!("{}\u{b0}", number(&format!("{}", f64::from(tenths) / 10.)));
            let now = framewarp::reach();
            let all = framewarp::REACHES;
            Choices::new(all.iter().map(|&r| name(r)).collect(), all.iter().position(|&r| r == now), Look::Levels).or(|| name(now))
        }
        Item::FrameWarpEdges => {
            let all = framewarp::Edges::ALL;
            let names = all.iter().map(|edges| tr(&format!("menu.frame_warp_edges.{}", edges.word()))).collect();
            Choices::new(names, all.iter().position(|&edges| edges == framewarp::edges()), Look::Segments)
        }
        Item::DlssFgRoute => switch(l.fg_route),
        Item::XefgMfg => switch(super::fg_reason::xefg_mfg_env().unwrap_or(l.xefg_mfg)),
        Item::MfgUnlocker => switch(super::fg_reason::mfg_unlocker_env().unwrap_or(l.mfg_unlocker)),
        Item::BackgroundCap => {
            let all = editor::BACKGROUND_CAPS;
            let names = all.iter().map(|&rate| if rate == 0 { tr("off") } else { fps(&rate.to_string()) }).collect();
            Choices::new(names, all.iter().position(|&rate| rate == frame::background_cap()), Look::Segments)
                .or(|| fps(&frame::background_cap().to_string()))
        }
        Item::Vrr => switch(frame::vrr_asked()),
        Item::FirstPerson => switch(crate::first_person::on()),
        Item::FirstPersonFov => fields(&crate::first_person::FIELDS_OF_VIEW, crate::first_person::fov_setting()),
        Item::FovOnFoot => fields(&crate::camera_fov::FIELDS_OF_VIEW, crate::camera_fov::on_foot_setting()),
        Item::FovVehicle => fields(&crate::camera_fov::FIELDS_OF_VIEW, crate::camera_fov::vehicle_setting()),
        Item::RainFix => switch(crate::rain_fix::on()),
        Item::Priority => {
            let now = priority::forced().unwrap_or_else(priority::setting).index();
            keyed(["menu.priority.normal", "menu.priority.above_normal"], now, Look::Segments)
        }
        Item::Cores => {
            let names = editor::PLACEMENTS.iter().map(|word| tr(&format!("menu.cores.{word}"))).collect();
            Choices::new(names, Some(cores::forced().map_or(l.placement, PlacementMode::index)), list_or(Look::Steps))
        }
        Item::Ecores => {
            let now = background_forced().map_or(l.ecores, Background::index);
            keyed(["menu.ecores.pipelines", "menu.ecores.all", "off"], now, list_or(Look::Steps))
        }
        Item::PipelineWorkers => {
            let all = editor::WORKERS;
            let names = all.iter().map(|&n| if n == 0 { tr("menu.pipeline_workers.auto") } else { n.to_string() }).collect();
            let forced = coroq_gpu::pipeline::workers_forced();
            let now = forced.map_or(Some(l.workers), |n| all.iter().position(|&w| w == n as u64));
            Choices::new(names, now, Look::Segments).or(|| forced.map_or_else(String::new, |n| n.to_string()))
        }
        Item::KeepAwake => switch(awake::forced().unwrap_or(!l.keep_awake_off)),
        Item::Switch(at) => switch_row(s, usize::from(at)),
        Item::Perf => switch(overlay::perf::visible()),
        Item::View => keyed(["panel.adv.views.0", "panel.adv.views.1"], usize::from(p.advanced), Look::Segments),
        Item::Corner => {
            Choices::new((0..4).map(|k| tr(&format!("panel.corners.{k}"))).collect(), Some(p.corner), list_or(Look::Steps))
        }
        Item::LargeFigure => {
            keyed(["panel.large_figure.displayed", "panel.large_figure.rendered"], usize::from(p.large_rendered), Look::Segments)
        }
        Item::SimpleClose => switch(p.simple_close),
        Item::SimpleBackground => switch(p.simple_background),
        Item::SimpleTopCenter => switch(p.simple_top_center),
        Item::SimpleFps => switch(p.simple_fps),
        Item::FlowShown => switch(p.flow_shown),
        Item::Opacity => percents(&opacity_steps(p.opacity), p.opacity, Look::Slider),
        Item::PanelScale => {
            let steps: Vec<u16> = PANEL_SCALES.iter().map(|&v| u16::from(v)).collect();
            factors(&steps, u16::from(p.scale), Look::Levels)
        }
        Item::Section(n) => switch(p.hidden & (1 << n) == 0),
        Item::ShaderBadge => switch(p.shader_badge),
        Item::Alerts => {
            let name = |mode: &advisor::Mode| match mode {
                advisor::Mode::Auto => tr("panel.alerts.auto"),
                advisor::Mode::Always => tr("panel.alerts.always"),
                advisor::Mode::Off => tr("off"),
            };
            Choices::new(advisor::Mode::ALL.iter().map(name).collect(), Some(alert_mode(p.alerts).index()), Look::Segments)
        }
        Item::PrepOverlay => {
            let full = overlay::prep_override().unwrap_or(p.prep_fullscreen);
            keyed(["panel.prep_overlay.badge", "panel.prep_overlay.fullscreen"], usize::from(full), Look::Segments)
        }
        Item::BenchSize => keyed(["panel.bench_sizes.0", "panel.bench_sizes.1"], usize::from(p.bench_full), Look::Segments),
        Item::BenchPlace => {
            let name = |k: usize| if k < 4 { tr(&format!("panel.corners.{k}")) } else { tr(&format!("panel.centers.{}", k - 4)) };
            Choices::new((0..BENCH_PLACES.len()).map(name).collect(), Some(p.bench_place), list_or(Look::Steps))
        }
        Item::Measure => switch(coroq_gpu::diag::session::measuring()),
        Item::KeyLayout => {
            let names = ["menu.keys.layout.classic", "menu.keys.layout.action"].map(tr).to_vec();
            let other = if p.base == bindings::Base::Unknown { "menu.keys.layout.unknown" } else { "menu.keys.layout.custom" };
            Choices::new(names, key_layout(p), Look::Segments).or(|| tr(other))
        }
        Item::KeyContext => {
            let names = bindings::Context::ALL.iter().map(|c| tr(&format!("menu.keys.context.{}", c.word()))).collect();
            Choices::new(names, Some(s.menu.key_context as usize), Look::List)
        }
        Item::PadContext => {
            let names = PAD_CONTEXTS.iter().map(|c| tr(&format!("menu.keys.context.{}", c.word()))).collect();
            Choices::new(names, PAD_CONTEXTS.iter().position(|&c| c == s.menu.pad_context), Look::List)
        }
        Item::NativeKbm => switch(p.native.enabled),
        Item::IgnoreKbm => {
            let ignored = kbm_ignore::forced().unwrap_or(p.ignore_kbm);
            keyed(["menu.kbm.active", "menu.kbm.pad"], usize::from(ignored), list_or(Look::Steps))
        }
        Item::MouseEnabled => switch(if mouse::forced_by_switch() { mouse::enabled() } else { p.mouse.enabled }),
        Item::MouseSensitivity => factors(&MouseSettings::STEPS, p.mouse.sensitivity, Look::Slider),
        Item::MouseInvert => switch(p.mouse.invert_y),
        Item::WheelInvert => switch(p.mouse.wheel_invert),
        Item::WheelZoom => switch(if mouse::zoom::forced_by_switch() { mouse::zoom::enabled() } else { p.mouse.wheel_zoom }),
        Item::VehicleCamera => {
            let all = VehicleCamera::ALL;
            let names = all.iter().map(|&mode| tr(super::vehicle_camera_key(mode))).collect();
            Choices::new(names, all.iter().position(|&mode| mode == p.mouse.vehicle_camera), list_or(Look::Steps))
        }
        Item::PadMenu => {
            let all = MenuOpen::ALL;
            let now = all.iter().position(|&way| way == p.menu_open);
            Choices::new(all.iter().map(|&way| pad_menu_name(way)).collect(), now, list_or(Look::Steps))
        }
        Item::Prompts => {
            let all = PromptStyle::ALL;
            let names = all.iter().map(|style| tr(&format!("menu.prompts.{}", style.word()))).collect();
            Choices::new(names, all.iter().position(|&style| style == p.prompts), list_or(Look::Steps))
        }
        Item::PadTriggers => switch(p.dualsense.adaptive_triggers),
        Item::PadIntensity => percents(&PadEffectSettings::STEPS, p.dualsense.trigger_intensity, Look::Segments),
        Item::PadLight => switch(p.dualsense.light_bar),
        Item::PadHaptics => switch(p.dualsense.haptics),
        Item::PadVibration => percents(&PadEffectSettings::STEPS, p.dualsense.vibration_intensity, Look::Segments),
        Item::Input(row) => input_rows::choices(p, row),
        Item::SoundDevice => sound_devices(),
        Item::SoundVolume => {
            let steps: Vec<u8> = (0..=100 / VOLUME_STEP).map(|k| k * VOLUME_STEP).collect();
            percents(&steps, session::volume().unwrap_or(100), Look::Slider)
        }
        Item::SoundMute => switch(session::mute_unfocused()),
        Item::SoundChannels => {
            let name = |c: &Channels| match c {
                Channels::Auto => tr("audio.channels.auto"),
                Channels::Stereo => tr("audio.channels.stereo"),
                other => other.word().into(),
            };
            let now = CHANNELS.iter().position(|&c| c == audio_endpoint::channels());
            Choices::new(CHANNELS.iter().map(name).collect(), now, Look::Segments)
        }
        Item::SoundLatency => {
            let names = LATENCIES.iter().map(|l| tr(&format!("audio.latency.{}", l.word()))).collect();
            Choices::new(names, LATENCIES.iter().position(|&l| l == audio::latency()), Look::Segments)
        }
        Item::Language => {
            let all: Vec<lang::Choice> = lang::Choice::offered().collect();
            let names = all
                .iter()
                .map(|choice| match choice {
                    lang::Choice::System => tr("system"),
                    lang::Choice::Lang(l) => l.label(lang::current()).into(),
                })
                .collect();
            Choices::new(names, all.iter().position(|&choice| choice == lang::choice()), Look::List)
        }
        Item::Dlc => switch(p.dlc.enabled),
        Item::DlcAddon(at) => switch(p.dlc.owned(usize::from(at))),
        Item::BodyWho => keyed(["candybody.who.lucia", "candybody.who.jason"], s.menu.body_who, Look::Segments),
        Item::Body(at) => {
            let limit = body_shape::BODY[usize::from(at)].limit;
            let steps: Vec<i16> = (-limit..=limit).collect();
            percents(&steps, body_shape::percent(s.menu.body_who, usize::from(at)), Look::Slider)
        }
        Item::Fx(at) => {
            let (row, now) = (&candyfx::ROWS[usize::from(at)], candyfx::value(usize::from(at)));
            match row.unit {
                candyfx::Unit::Switch => switch(now != 0),
                candyfx::Unit::Percent => percents(&row.steps(), now, Look::Slider),
                candyfx::Unit::Kelvin => {
                    let steps = row.steps();
                    let names = steps.iter().map(|kelvin| format!("{kelvin} K")).collect();
                    Choices::new(names, steps.iter().position(|&kelvin| kelvin == now), Look::Slider)
                }
            }
        }
        Item::Title(_)
        | Item::Fold(_)
        | Item::Picker
        | Item::BodyReset
        | Item::CycleKey
        | Item::Hotkey
        | Item::Limiter
        | Item::Bind(_)
        | Item::ResetKeys
        | Item::PadButton(_)
        | Item::ResetPad
        | Item::Restart
        | Item::AchFilter
        | Item::AchTrophy
        | Item::AchEntry(_)
        | Item::AchInfo(_)
        | Item::About(_) => return None,
    })
}

pub(super) fn switch_forced(at: usize) -> Option<&'static str> {
    switches::forced_by(at)
}
