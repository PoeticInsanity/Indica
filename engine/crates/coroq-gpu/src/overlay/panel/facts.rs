// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::limiter::Limit;
use super::super::upscaling::{For, Upscaling};
use super::extra::Extra;
use super::rates::rates;
use super::system::{Info, Sample, Upscaler};
use super::words::Words;
use crate::device::console::Console;
use crate::host::Slower;
use crate::memory::card_budget::pressure::Warning;
use crate::memory::card_budget::{Source, taken_by_others};
use crate::memory::host_pools::Pool;
use crate::presentation::framegen::automatic::{Reason, SUSPEND_UNDER_FPS};
use crate::presentation::low_latency::By;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Beside {
    Rendered(f32),
    Displayed(f32),
    Limit(u32),
    Refresh(u32),
    Extra([u32; 2]),
    Frame(f32),
}

impl Beside {
    pub fn limit(self, w: &Words) -> Option<(&str, u32)> {
        match self {
            Beside::Limit(rate) => Some((&w.limit, rate)),
            Beside::Refresh(rate) => Some((&w.limit_of_vrr, rate)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rate {
    pub hero: Option<f32>,
    pub other: Option<Beside>,
    pub limit: Option<Beside>,
    pub extra: Option<Beside>,
    pub frame_ms: Option<f32>,
    each: f32,
}

impl Rate {
    pub fn of(s: &Sample, large_rendered: bool) -> Rate {
        let t = &s.timing;
        let seen = rates(t.fps, t.displayed, s.generating.map(|(_, n)| n));
        let rendered = seen.generation.and_then(|g| g.rendered);
        let (hero, other, each) = match (seen.headline, rendered) {
            (Some(displayed), Some(rendered)) if large_rendered => {
                (Some(rendered), Some(Beside::Displayed(displayed)), 1.0)
            }
            (Some(displayed), Some(rendered)) => (Some(displayed), Some(Beside::Rendered(rendered)), seen.each()),
            (rate, _) => (rate, None, 1.0),
        };
        Rate {
            hero,
            other,
            limit: match s.limit {
                Some(Limit::FrameCap) => s.cap.map(Beside::Limit),
                Some(Limit::Refresh) => s.cap.map(Beside::Refresh),
                _ => None,
            },
            extra: game_and_extra(s).map(Beside::Extra),
            frame_ms: Some(t.frame_ms).filter(|ms| ms.is_finite() && *ms > 0.0),
            each,
        }
    }

    pub fn beside(&self) -> Option<Beside> {
        self.other.or(self.extra).or(self.limit).or(self.frame_ms.map(Beside::Frame))
    }

    pub fn flow(&self) -> Option<u32> {
        match self.extra? {
            Beside::Extra([_, flow]) => Some(flow),
            _ => None,
        }
    }

    pub fn flow_above(&self) -> Option<u32> {
        self.flow().filter(|_| !matches!(self.other, Some(Beside::Rendered(_))))
    }

    pub fn flow_below(&self) -> Option<u32> {
        self.flow().filter(|_| matches!(self.other, Some(Beside::Rendered(_))))
    }

    pub fn low(&self, of_rendered: Option<f32>) -> Option<f32> {
        of_rendered.map(|rate| rate * self.each)
    }
}

fn game_and_extra(s: &Sample) -> Option<[u32; 2]> {
    let [all, extra] = [s.timing.fps, s.timing.extra].map(|rate| rate.round_ties_even() as u32);
    (*s.extra.as_ref()? == Extra::Drawn).then(|| [all.saturating_sub(extra), extra])
}

pub(crate) fn extra_frames(s: &Sample, steps: bool) -> Option<(&str, Option<String>)> {
    let said = match s.extra.as_ref()? {
        Extra::Kept(why) => Some(why.clone()),
        Extra::Drawn => flow(s).filter(|_| !steps).map(|step| step.value),
    };
    Some((&s.words.extra.name, said))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Cpu,
    Gpu,
}

pub(crate) fn held_by(s: &Sample) -> Option<Part> {
    match s.limit? {
        Limit::Gpu => Some(Part::Gpu),
        Limit::Cpu | Limit::Shaders => Some(Part::Cpu),
        Limit::Unknown | Limit::FrameCap | Limit::Refresh | Limit::Vram | Limit::Ram => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TimeScale {
    pub target_ms: Option<f32>,
    pub full_ms: f32,
}

pub(crate) fn time_scale(s: &Sample) -> TimeScale {
    let t = &s.timing;
    let pictures = s.generating.map_or(1, |(_, n)| n + 1) as f32;
    let target_ms = s
        .interval_ms
        .or_else(|| s.refresh_hz.map(|hz| 1000.0 * pictures / hz as f32))
        .or_else(|| (t.fps > 0.0).then(|| 1000.0 / if t.fps >= 60.0 { 60.0 } else { 30.0 }));
    let full_ms = [target_ms, t.cpu_ms, t.gpu_ms].into_iter().flatten().fold(t.frame_ms, f32::max);
    TimeScale { target_ms, full_ms: full_ms.max(1.0) }
}

pub(crate) fn latency(s: &Sample) -> Option<(&str, String)> {
    let latency = s.timing.latency?;
    let name = if latency.estimated { &s.words.latency_estimated } else { &s.words.latency };
    Some((name, format!("{:.0}", latency.ms)))
}

pub(crate) fn gib(bytes: u64) -> f32 {
    (bytes as f64 / f64::from(1u32 << 30)) as f32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Level {
    Fine,
    High,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Room {
    pub used: u64,
    pub total: u64,
    pub level: Level,
}

impl Room {
    pub fn fraction(&self) -> f32 {
        (self.used as f64 / self.total.max(1) as f64).min(1.0) as f32
    }

    pub fn used_text(&self, w: &Words) -> String {
        w.number(gib(self.used), 1)
    }

    pub fn total_text(&self, w: &Words) -> String {
        let total = gib(self.total);
        let whole = (total - total.round()).abs() <= 0.15 || total >= 32.0;
        format!("/ {} {}", w.number(total, usize::from(!whole)), w.memory_unit)
    }
}

const HIGH: u64 = 90;
const FULL: u64 = 97;

pub(crate) fn video_memory(s: &Sample) -> Option<Room> {
    let (used, budget) = s.vram.filter(|&(_, budget)| budget > 0)?;
    let needed = used.saturating_sub(s.vram_cache);
    let over = |bytes: u64, percent: u64| u128::from(bytes) * 100 >= u128::from(budget) * u128::from(percent);
    let level = if used > budget || over(needed, FULL) {
        Level::Full
    } else if over(needed, HIGH) || over(used, FULL) {
        Level::High
    } else {
        Level::Fine
    };
    Some(Room { used, total: s.vram_capacity.max(budget), level })
}

pub(crate) fn pc_memory(s: &Sample) -> Option<Room> {
    let (used, total) = s.ram.filter(|&(_, total)| total > 0)?;
    Some(Room { used, total, level: Level::Fine })
}

const LEAST_USE: u64 = 1 << 26;

pub(crate) fn memory_uses(s: &Sample) -> Vec<(String, u64)> {
    let names = &s.words.uses;
    let of = |pools: &[Pool]| -> u64 {
        s.pools.iter().filter(|(pool, _)| pool.is_some_and(|p| pools.contains(&p))).map(|&(_, bytes)| bytes).sum()
    };
    let textures = of(&[Pool::Streamed, Pool::Textures]);
    let kept = s.vram_cache.min(textures);
    let other = s.pools.iter().filter(|(pool, _)| pool.is_none()).map(|&(_, bytes)| bytes).sum();
    let mut uses = vec![
        (&names.textures, textures - kept),
        (&names.kept, kept),
        (&names.ray_tracing, of(&[Pool::RayTracing])),
        (&names.generation, of(&[Pool::FrameGen])),
        (&names.buffers, of(&[Pool::Copies, Pool::FedHeap, Pool::Geometry, Pool::Bind, Pool::Upload])),
        (&names.surfaces, of(&[Pool::AliasPool])),
        (&names.other, other),
    ];
    uses.retain(|&(_, bytes)| bytes >= LEAST_USE);
    uses.sort_by_key(|&(_, bytes)| std::cmp::Reverse(bytes));
    uses.truncate(3);
    uses.into_iter().map(|(name, bytes)| (name.clone(), bytes)).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Note {
    pub warning: bool,
    pub text: String,
}

fn memory_warning(s: &Sample) -> Option<String> {
    let notes = &s.words.notes;
    let text = match s.warning? {
        Warning::CommitFull => &notes.memory,
        Warning::OverBudget | Warning::CardFull => match s.vram_source {
            Some(Source::Launcher) => &notes.vram_limit,
            Some(Source::Margin) => &notes.memory,
            Some(Source::Dxgi | Source::Physical) | None => {
                let budget = s.vram.map_or(0, |(_, budget)| budget);
                if taken_by_others(s.vram_source, budget, s.vram_capacity) {
                    &notes.vram_shared
                } else if video_memory(s).is_some_and(|room| room.level == Level::Full) {
                    &notes.vram_full
                } else {
                    &notes.vram
                }
            }
        },
    };
    Some(text.clone())
}

pub(crate) fn note(s: &Sample) -> Option<Note> {
    note_after(s, memory_warning(s))
}

pub(crate) fn note_left(s: &Sample) -> Option<Note> {
    note_after(s, memory_warning(s).filter(|_| !s.warning_dismissed))
}

pub(crate) fn session_note(s: &Sample) -> Option<Note> {
    let notes = &s.words.notes;
    let text = match s.slower? {
        Slower::Traced => notes.traced.clone(),
        Slower::AfterALoss { flow: false, shaders: false } => notes.after_loss.clone(),
        Slower::AfterALoss { flow, shaders } => {
            let paused = [(flow, &notes.flow), (shaders, &notes.our_shaders)].into_iter().filter_map(|(it, name)| it.then_some(name.as_str()));
            notes.paused_after_loss.replace("{0}", &paused.collect::<Vec<_>>().join(&notes.between))
        }
    };
    Some(Note { warning: false, text })
}

fn note_after(s: &Sample, memory: Option<String>) -> Option<Note> {
    let notes = &s.words.notes;
    let rays = || s.rt_unavailable.then_some(&notes.rays).or(s.rt_failed.then_some(&notes.rays_failed)).cloned();
    if let Some(text) = memory.or_else(rays) {
        return Some(Note { warning: true, text });
    }
    let making = s.making.map(|n| if n == 1 { notes.making_one.clone() } else { notes.making.replace("{0}", &n.to_string()) });
    let arc = || s.arc_limited.then(|| notes.arc.clone());
    let suspended = || {
        s.fg_suspended.map(|reason| match reason {
            Reason::VramShort => notes.no_room.clone(),
            Reason::LowBase | Reason::Rearmed => notes.low_base.replace("{0}", &format!("{SUSPEND_UNDER_FPS:.0}")),
        })
    };
    let waits = || s.fg_waits.then(|| notes.paused.clone());
    let flow = || s.flow_costs.then(|| notes.flow_costs.clone());
    let fewer = || s.fewer.map(|[each, chosen]| notes.fewer.replace("{0}", &(each + 1).to_string()).replace("{1}", &(chosen + 1).to_string()));
    making.or_else(arc).or_else(suspended).or_else(waits).or_else(flow).or_else(fewer).map(|text| Note { warning: false, text })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub value: String,
    pub short: Option<String>,
    pub name: String,
    pub cost: Option<String>,
    pub paused: bool,
}

fn step(value: String, name: &str) -> Step {
    Step { value, short: None, name: name.to_owned(), cost: None, paused: false }
}

fn picture([w, h]: [u32; 2]) -> String {
    format!("{w} \u{d7} {h}")
}

fn upscaler_name(up: Upscaler, fsr: Option<&str>) -> String {
    match up {
        Upscaler::Dlss => "DLSS".to_owned(),
        Upscaler::Xess => "XeSS".to_owned(),
        Upscaler::Fsr => match fsr.and_then(|v| v.split_once('.')) {
            Some((major, _)) if major != "3" => format!("FSR {major}"),
            Some((major, rest)) => format!("FSR {major}.{}", rest.split('.').next().unwrap_or_default()),
            None => "FSR".to_owned(),
        },
    }
}

fn upscaling(s: &Sample) -> Option<Step> {
    let w = &s.words;
    let name = &w.path.upscaling;
    let (up, mode) = match s.upscaling {
        Upscaling::Running(up, mode) => (up, mode),
        Upscaling::TurnedOff(up, why) => {
            let name = if why == For::Generation { &w.path.for_generation } else { name };
            return Some(step(upscaler_name(up, s.fsr.as_deref()), name));
        }
        Upscaling::TitleAa => return Some(step(w.title_aa.clone(), name)),
        Upscaling::Off => return None,
    };
    let upscaler = upscaler_name(up, s.fsr.as_deref());
    if mode == 0 {
        let value = if up == Upscaler::Dlss { "DLAA".to_owned() } else { format!("{upscaler} {}", w.native_aa) };
        return Some(step(value, name));
    }
    if let Some(percent) = s.custom {
        return Some(step(format!("{upscaler} {}", w.percent(percent as f32)), name));
    }
    let [value, short] = [false, true].map(|short| format!("{upscaler} {}", w.mode(mode, short)).trim_end().to_owned());
    Some(Step { short: (short != value).then_some(short), ..step(value, name) })
}

fn flow(s: &Sample) -> Option<Step> {
    let w = &s.words;
    let paused = *s.extra.as_ref()? != Extra::Drawn;
    let adds = game_and_extra(s).map_or_else(|| w.extra.paused.clone(), |[_, extra]| format!("+{extra} {}", w.fps));
    Some(Step { paused, ..step(adds, &w.extra.name) })
}

pub(crate) fn path(s: &Sample) -> Vec<Step> {
    let names = &s.words.path;
    let render = match (s.render, &s.scaling) {
        (Some(([w, h, _, _], _)), _) => Some([w, h]),
        (None, Some(chain)) => Some(chain.render).filter(|&size| s.output.is_some_and(|out| out != size)),
        (None, None) => None,
    };
    let units = &s.words.units;
    let screen = s.refresh_hz.map(|hz| format!("{hz} {}{}", units.hertz, if s.hdr10 { " HDR10" } else { "" }));
    let cost = |ms: Option<f32>| ms.map(|ms| format!("{} {}", s.words.number(ms, 1), units.ms));
    let render = render.filter(|[w, h]| *w > 0 && *h > 0).map(|size| step(picture(size), &names.render));
    let upscaling = upscaling(s);
    let (small, whole) = if render.is_some() || upscaling.is_some() { (flow(s), None) } else { (None, flow(s)) };
    [
        render,
        small,
        upscaling,
        s.dlss5.map(|scale| Step { cost: cost(s.timing.neural_ms), ..step(s.words.percent(scale * 100.0), "DLSS 5") }),
        s.output.map(|size| step(picture(size), &names.output)),
        whole,
        s.generating.map(|(g, n)| Step {
            cost: cost(s.timing.generation_ms),
            ..step(format!("{} \u{d7}{}", g.name(), n + 1), &names.generation)
        }),
        screen.or_else(|| s.hdr10.then(|| "HDR10".to_owned())).map(|value| step(value, &names.screen)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub(crate) fn release(given: Option<&str>) -> String {
    let number = |v: &&str| {
        v.len() <= 32
            && v.starts_with(|c: char| c.is_ascii_digit())
            && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
    };
    match given.map(str::trim).filter(number) {
        Some(version) => coroq_base::display_version(version),
        None => coroq_base::DISPLAY_VERSION.to_owned(),
    }
}

fn model(card: &str) -> &str {
    let ranged = |maker| card.strip_prefix(maker).filter(|rest: &&str| ["RTX ", "GTX ", "RX "].iter().any(|range| rest.starts_with(range)));
    ranged("GeForce ").or_else(|| ranged("Radeon ")).unwrap_or(card)
}

fn low_latency(s: &Sample) -> Option<String> {
    s.low_latency.map(|now| if now.by == By::Coroq { s.words.low_latency.clone() } else { now.name().to_owned() })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Foot {
    pub release: String,
    pub about: Vec<String>,
    pub machine: Vec<String>,
}

impl Foot {
    pub fn of(s: &Sample, info: Option<&Info>, release: &str) -> Foot {
        let w = &s.words;
        let mut about = vec![w.consoles[usize::from(s.console == Console::SeriesS)].clone()];
        about.extend(low_latency(s));
        if !s.ray_tracing {
            about.push(w.rays_off.clone());
        }
        let mut machine = info.map_or_else(Vec::new, |info| vec![info.cpu.clone(), model(&info.gpu).to_owned()]);
        machine.retain(|name| !name.is_empty());
        Foot { release: release.to_owned(), about, machine }
    }
}

pub(crate) fn foot(s: &Sample, info: Option<&Info>, release: &str) -> Vec<String> {
    let w = &s.words;
    let mut parts = vec![format!("Indica {release}"), w.consoles[usize::from(s.console == Console::SeriesS)].clone()];
    if let Some(info) = info {
        parts.extend([info.cpu.clone(), info.gpu.clone()]);
        if !info.driver.is_empty() {
            parts.push(w.driver.replace("{0}", &info.driver));
        }
        parts.push(info.os.clone());
    }
    parts.extend(low_latency(s));
    if !s.ray_tracing {
        parts.push(w.rays_off.clone());
    }
    parts.retain(|part| !part.is_empty());
    parts
}

pub(crate) fn played(s: &Sample) -> String {
    let minutes = s.played.as_secs() / 60;
    s.words.played.replace("{0}", &format!("{}:{:02}", minutes / 60, minutes % 60))
}

#[cfg(test)]
mod tests {
    use super::super::given::{self, State};
    use super::super::words::LOCALES;
    use super::*;
    use crate::memory::host_pools::Pool;
    use crate::overlay::latency::Latency;
    use crate::presentation::framegen::dlssfg::Generator;
    use crate::presentation::low_latency::{InUse, Row};

    fn sample(state: State) -> Sample {
        given::sample(state, Words::in_language("en"))
    }

    #[test]
    fn the_second_line_says_the_first_thing_that_applies() {
        let beside = |state| Rate::of(&sample(state), false).beside();
        assert_eq!(beside(State::Generation), Some(Beside::Rendered(43.0)));
        assert_eq!(beside(State::Limit), Some(Beside::Limit(60)));
        let of_the_screen = Sample { limit: Some(Limit::Refresh), cap: Some(138), ..sample(State::Limit) };
        let refresh = Rate::of(&of_the_screen, false).beside().unwrap();
        assert_eq!((refresh, refresh.limit(&of_the_screen.words)), (Beside::Refresh(138), Some(("VRR limit", 138))));
        assert_eq!(beside(State::Processor), Some(Beside::Frame(21.3)));
        let mut both = sample(State::Generation);
        (both.limit, both.cap) = (Some(Limit::FrameCap), Some(130));
        assert_eq!(Rate::of(&both, false).beside(), Some(Beside::Rendered(43.0)));
        let mut cap_not_reached = sample(State::Processor);
        cap_not_reached.cap = Some(60);
        assert_eq!(Rate::of(&cap_not_reached, false).beside(), Some(Beside::Frame(21.3)));
        assert_eq!(Rate::of(&Sample::default(), false).beside(), None);
    }

    #[test]
    fn the_extra_frames_are_counted_apart_or_say_why_there_are_none() {
        let mut s = sample(State::Extra);
        let rate = Rate::of(&s, false);
        assert_eq!((rate.hero, rate.beside()), (Some(132.0), Some(Beside::Extra([66, 66]))));
        assert_eq!(extra_frames(&s, true), Some(("Indica Flow", None)), "the steps say what it adds");
        assert_eq!(extra_frames(&s, false), Some(("Indica Flow", Some("+66 FPS".to_owned()))), "no step to say it");
        (s.limit, s.cap) = (Some(Limit::FrameCap), Some(132));
        assert_eq!(Rate::of(&s, true).beside(), Some(Beside::Extra([66, 66])), "before the limit");
        (s.timing.fps, s.timing.extra) = (66.6, 33.3);
        assert_eq!(game_and_extra(&s), Some([34, 33]), "the two make the large figure");
        s.extra = Some(Extra::Kept("the row's reason".to_owned()));
        for steps in [true, false] {
            assert_eq!(extra_frames(&s, steps), Some(("Indica Flow", Some("the row's reason".to_owned()))));
        }
        assert_eq!(Rate::of(&s, false).beside(), Some(Beside::Limit(132)));
        s.extra = None;
        assert_eq!((extra_frames(&s, true), Rate::of(&s, false).extra), (None, None), "turned off: nothing is said");
    }

    #[test]
    fn what_is_rendered_is_the_games_frames_and_the_extra_ones_and_what_is_displayed_is_all() {
        let s = sample(State::ExtraGenerated);
        let [shown, turned] = [false, true].map(|large_rendered| Rate::of(&s, large_rendered));
        assert_eq!((shown.hero, shown.other, shown.extra), (Some(160.0), Some(Beside::Rendered(80.0)), Some(Beside::Extra([40, 40]))));
        assert_eq!((shown.flow_above(), shown.flow_below()), (None, Some(40)), "told beside the rendered frames");
        assert_eq!((turned.hero, turned.other), (Some(80.0), Some(Beside::Displayed(160.0))));
        assert_eq!((turned.flow_above(), turned.flow_below()), (Some(40), None));
        let alone = Rate::of(&sample(State::Extra), false);
        assert_eq!((alone.flow_above(), alone.flow_below()), (Some(66), None));
        let none = Rate::of(&sample(State::Generation), false);
        assert_eq!((none.flow_above(), none.flow_below()), (None, None));
    }

    #[test]
    fn the_large_figure_turns_the_two_rates_round_only_while_frames_are_generated() {
        let s = sample(State::Generation);
        let shown = Rate::of(&s, false);
        assert_eq!((shown.hero, shown.other), (Some(128.0), Some(Beside::Rendered(43.0))));
        let turned = Rate::of(&s, true);
        assert_eq!((turned.hero, turned.other), (Some(43.0), Some(Beside::Displayed(128.0))));
        for state in [State::Limit, State::Processor, State::Shaders] {
            let s = sample(state);
            assert_eq!(Rate::of(&s, true), Rate::of(&s, false));
        }
    }

    #[test]
    fn a_low_is_told_in_the_units_of_the_large_figure() {
        let s = sample(State::Generation);
        let low = s.pacing.unwrap().low1;
        assert_eq!(Rate::of(&s, true).low(low), low);
        assert_eq!(Rate::of(&s, false).low(low).map(f32::round), Some(96.0));
        assert_eq!(Rate::of(&s, false).low(None), None);
    }

    #[test]
    fn a_latency_is_in_whole_milliseconds_and_says_when_it_is_estimated() {
        let mut s = sample(State::Limit);
        for (ms, estimated, said) in [(41.4, false, ("latency", "41")), (41.6, true, ("estimated latency", "42"))] {
            s.timing.latency = Some(Latency { ms, estimated });
            assert_eq!(latency(&s), Some((said.0, said.1.to_owned())));
        }
        assert_eq!(latency(&sample(State::Unknown)), None);
    }

    #[test]
    fn only_a_known_culprit_is_written_in_flame() {
        assert_eq!(held_by(&sample(State::Generation)), Some(Part::Gpu));
        assert_eq!(held_by(&sample(State::Processor)), Some(Part::Cpu));
        assert_eq!(held_by(&sample(State::Shaders)), Some(Part::Cpu));
        assert_eq!(held_by(&sample(State::Limit)), None);
        let mut s = sample(State::Generation);
        for limit in [None, Some(Limit::Unknown), Some(Limit::Vram), Some(Limit::Ram), Some(Limit::FrameCap), Some(Limit::Refresh)] {
            s.limit = limit;
            assert_eq!(held_by(&s), None, "{limit:?}");
        }
    }

    #[test]
    fn the_target_is_the_limit_then_the_screen_then_the_nearest_usual_rate() {
        let near = |a: Option<f32>, b: f32| (a.unwrap() - b).abs() < 0.01;
        let mut s = sample(State::Generation);
        assert!(near(time_scale(&s).target_ms, 3000.0 / 144.0));
        s.generating = None;
        assert!(near(time_scale(&s).target_ms, 1000.0 / 144.0));
        s.interval_ms = Some(25.0);
        assert!(near(time_scale(&s).target_ms, 25.0));
        (s.interval_ms, s.refresh_hz) = (None, None);
        assert!(near(time_scale(&s).target_ms, 1000.0 / 30.0));
        s.timing.fps = 71.0;
        assert!(near(time_scale(&s).target_ms, 1000.0 / 60.0));
        assert_eq!(time_scale(&Sample::default()).target_ms, None);
    }

    #[test]
    fn both_time_bars_fit_their_scale() {
        for state in State::ALL {
            let s = sample(state);
            let scale = time_scale(&s);
            for ms in [s.timing.cpu_ms, s.timing.gpu_ms, scale.target_ms].into_iter().flatten() {
                assert!(ms <= scale.full_ms, "{state:?}");
            }
        }
    }

    #[test]
    fn memory_kept_in_reserve_does_not_raise_the_alarm() {
        const GIB: u64 = 1 << 30;
        let mut s = Sample { vram: Some((4 * GIB, 8 * GIB)), vram_capacity: 8 * GIB, ..Sample::default() };
        let mut level = |used: u64, kept: u64| {
            (s.vram, s.vram_cache) = (Some((used * GIB / 100, 8 * GIB)), kept * GIB / 100);
            video_memory(&s).unwrap().level
        };
        assert_eq!(level(700, 0), Level::Fine);
        assert_eq!(level(721, 0), Level::High);
        assert_eq!(level(740, 40), Level::Fine);
        assert_eq!(level(777, 0), Level::Full);
        assert_eq!(level(777, 60), Level::High);
        assert_eq!(level(801, 300), Level::Full);
        assert_eq!(video_memory(&Sample::default()), None);
    }

    #[test]
    fn the_size_shown_is_the_cards_unless_windows_gives_more() {
        const GIB: u64 = 1 << 30;
        let w = Words::in_language("en");
        let text = |capacity: u64, budget: u64| {
            let s = Sample { vram: Some((GIB, budget)), vram_capacity: capacity, ..Sample::default() };
            video_memory(&s).unwrap().total_text(&w)
        };
        assert_eq!(text(16 * GIB - (90 << 20), 15 * GIB), "/ 16 GB");
        assert_eq!(text(GIB / 2, 11 * GIB), "/ 11 GB");
        assert_eq!(text(13 * GIB / 2, 6 * GIB), "/ 6.5 GB");
        let s = Sample { vram: Some((GIB, 6 * GIB)), vram_capacity: 13 * GIB / 2, ..Sample::default() };
        assert_eq!(video_memory(&s).unwrap().total_text(&Words::in_language("fr")), "/ 6,5 Go");
    }

    #[test]
    fn the_three_largest_uses_of_video_memory_are_named_once() {
        let s = sample(State::Generation);
        let uses = memory_uses(&s);
        let said: Vec<(&str, f32)> = uses.iter().map(|(name, bytes)| (name.as_str(), (gib(*bytes) * 10.0).round() / 10.0)).collect();
        assert_eq!(said, [("textures", 5.1), ("ray tracing", 1.2), ("cached", 1.0)]);
        let tiny = Sample { pools: vec![(Some(Pool::RayTracing), 1 << 20)], ..Sample::default() };
        assert_eq!(memory_uses(&tiny), []);
    }

    #[test]
    fn one_note_is_said_and_the_most_useful_first() {
        let mut s = Sample { words: sample(State::Limit).words, ..Sample::default() };
        assert_eq!(note(&s), None);
        s.flow_costs = true;
        assert!(!note(&s).unwrap().warning && note(&s).unwrap().text.contains("Indica Flow"));
        assert_eq!(note(&s.without_flow()), None, "Indica Flow is not named: nothing about it here either");
        s.fg_waits = true;
        assert_eq!(note(&s).unwrap(), Note { warning: false, text: s.words.notes.paused.clone() });
        s.fg_suspended = Some(Reason::LowBase);
        assert!(!note(&s).unwrap().warning && note(&s).unwrap().text.contains("30"));
        s.arc_limited = true;
        assert_eq!(note(&s).unwrap(), Note { warning: false, text: s.words.notes.arc.clone() });
        s.making = Some(12);
        assert_eq!(note(&s).unwrap(), Note { warning: false, text: "Compiling 12 shaders".to_owned() });
        s.making = Some(1);
        assert_eq!(note(&s).unwrap().text, "Compiling 1 shader");
        s.rt_failed = true;
        assert_eq!(note(&s).unwrap(), Note { warning: true, text: s.words.notes.rays_failed.clone() });
        s.rt_unavailable = true;
        assert_eq!(note(&s).unwrap(), Note { warning: true, text: s.words.notes.rays.clone() });
        s.warning = Some(Warning::CommitFull);
        assert_eq!(note(&s).unwrap().text, s.words.notes.memory);
        s.warning = Some(Warning::CardFull);
        assert_eq!(note(&s).unwrap().text, "Video memory is almost full. Lower Texture detail.");
        assert_eq!(note(&sample(State::Full)).unwrap().text, "Video memory is full. Lower Texture detail.");
        (s.vram, s.vram_capacity, s.vram_source) = (Some((5 << 30, 5 << 30)), 8 << 30, Some(Source::Dxgi));
        assert_eq!(note(&s).unwrap().text, s.words.notes.vram_shared);
        s.vram_source = Some(Source::Launcher);
        assert_eq!(note(&s).unwrap().text, s.words.notes.vram_limit);
    }

    #[test]
    fn a_session_with_diagnostics_or_after_a_lost_card_is_told_apart_from_the_passing_notes() {
        let plain = Sample { words: sample(State::Limit).words, ..Sample::default() };
        assert_eq!(session_note(&plain), None);
        let mut said = Vec::new();
        for (code, _) in LOCALES {
            let words: std::sync::Arc<Words> = Words::in_language(code).into();
            let lost = [(true, true), (true, false), (false, true)].map(|(flow, shaders)| Slower::AfterALoss { flow, shaders });
            for slower in [Slower::Traced].into_iter().chain(lost) {
                let s = Sample { words: words.clone(), slower: Some(slower), making: Some(12), ..Sample::default() };
                let told = session_note(&s).expect("its line");
                let names = [&words.notes.flow, &words.notes.our_shaders].map(|name| told.text.contains(name.as_str()));
                let paused = if let Slower::AfterALoss { flow, shaders } = slower { [flow, shaders] } else { [false; 2] };
                assert_eq!(names, paused, "{code}: {}", told.text);
                let quiet = session_note(&s.without_flow()).expect("a line of its own");
                assert!(!quiet.text.contains("Flow") && (paused[0] || quiet == told), "{code}: {}", quiet.text);
                for told in [told, quiet] {
                    assert!(!told.warning && !told.text.contains('{'), "{code}: {}", told.text);
                    assert!(note(&s).is_some_and(|passing| passing != told), "{code}: the shaders are still counted");
                    said.push(told.text);
                }
            }
        }
        said.sort();
        said.dedup();
        assert_eq!(said.len(), 5 * LOCALES.len());
    }

    #[test]
    fn a_memory_alert_the_player_closed_stays_out_of_the_small_panels() {
        let mut s = sample(State::Full);
        let full = note(&s);
        assert!(full.as_ref().is_some_and(|n| n.warning) && note_left(&s) == full);
        s.warning_dismissed = true;
        assert_eq!((note(&s), note_left(&s)), (full, None));
        s.rt_unavailable = true;
        assert_eq!(note_left(&s), Some(Note { warning: true, text: s.words.notes.rays.clone() }));
    }

    #[test]
    fn the_path_leaves_out_what_does_not_exist() {
        let said = |s: &Sample| path(s).into_iter().map(|step| (step.value, step.name)).collect::<Vec<_>>();
        let of = |pairs: &[(&str, &str)]| pairs.iter().map(|&(v, n)| (v.to_owned(), n.to_owned())).collect::<Vec<_>>();
        let mut s = sample(State::Generation);
        assert_eq!(
            said(&s),
            of(&[
                ("1280 \u{d7} 720", "game render"),
                ("DLSS Performance", "upscaling"),
                ("75%", "DLSS 5"),
                ("2560 \u{d7} 1440", "output"),
                ("DLSS \u{d7}3", "generation"),
                ("144 Hz", "screen"),
            ])
        );
        let costs = |s: &Sample| path(s).into_iter().filter_map(|step| step.cost).collect::<Vec<_>>();
        assert_eq!(costs(&s), ["3.4 ms", "2.6 ms"]);
        (s.timing.neural_ms, s.timing.generation_ms) = (None, None);
        assert!(costs(&s).is_empty());
        s.hdr10 = true;
        (s.dlss5, s.generating) = (None, Some((Generator::Fsr, 1)));
        (s.upscaling, s.render) = (Upscaling::Off, None);
        assert_eq!(said(&s), of(&[("2560 \u{d7} 1440", "output"), ("FSR \u{d7}2", "generation"), ("144 Hz HDR10", "screen")]));
        assert_eq!(path(&Sample::default()), []);
    }

    #[test]
    fn the_extra_frames_stand_right_after_the_picture_the_game_draws() {
        let said = |s: &Sample| path(s).into_iter().take(3).map(|step| (step.value, step.name, step.paused)).collect::<Vec<_>>();
        let of = |steps: [(&str, &str, bool); 3]| steps.map(|(value, name, paused)| (value.to_owned(), name.to_owned(), paused)).to_vec();
        let (render, upscaled) = (("1280 \u{d7} 720", "game render", false), ("DLSS Performance", "upscaling", false));
        let mut s = sample(State::Extra);
        assert_eq!(said(&s), of([render, ("+66 FPS", "Indica Flow", false), upscaled]));
        s.extra = Some(Extra::Kept("the row's reason".to_owned()));
        assert_eq!(said(&s), of([render, ("paused", "Indica Flow", true), upscaled]), "it keeps its place");
        s.extra = None;
        assert_eq!(said(&s), of([render, upscaled, ("2560 \u{d7} 1440", "output", false)]), "turned off: no step");
        (s.extra, s.upscaling, s.render) = (Some(Extra::Drawn), Upscaling::Off, None);
        let whole = [("2560 \u{d7} 1440", "output", false), ("+66 FPS", "Indica Flow", false), ("144 Hz", "screen", false)];
        assert_eq!(said(&s), of(whole), "nothing is upscaled: the output is what the game draws");
    }

    #[test]
    fn the_step_adds_the_frames_that_are_named_beside_the_figures() {
        for state in [State::Extra, State::ExtraGenerated, State::ExtraWide] {
            let mut s = sample(state);
            for extra in [s.timing.extra, 33.3, 39.5, 40.5] {
                s.timing.extra = extra;
                let step = path(&s).into_iter().find(|step| step.name == "Indica Flow").unwrap();
                for large_rendered in [false, true] {
                    let flow = Rate::of(&s, large_rendered).flow().unwrap();
                    assert_eq!(step.value, format!("+{flow} FPS"), "{state:?} {extra}");
                }
            }
        }
    }

    #[test]
    fn an_upscaler_turned_off_is_not_said_to_upscale_while_frames_are_generated() {
        let said = |upscaling, fsr: Option<&str>| {
            let s = Sample {
                words: Words::in_language("en").into(),
                upscaling,
                fsr: fsr.map(str::to_owned),
                custom: Some(77),
                ..Sample::default()
            };
            super::upscaling(&s).map(|step| (step.value, step.name, step.short))
        };
        let of = |value: &str, name: &str| Some((value.to_owned(), name.to_owned(), None));
        assert_eq!(said(Upscaling::TurnedOff(Upscaler::Dlss, For::Generation), None), of("DLSS", "for generation"));
        assert_eq!(said(Upscaling::TurnedOff(Upscaler::Fsr, For::Generation), Some("4.0.2")), of("FSR 4", "for generation"));
        assert_eq!(said(Upscaling::TurnedOff(Upscaler::Dlss, For::Console), None), of("DLSS", "upscaling"));
        assert_eq!(said(Upscaling::Off, None), None);
    }

    #[test]
    fn an_upscaler_is_named_with_its_version_and_mode() {
        let value = |up, mode, fsr: Option<&str>, custom| {
            let s = Sample {
                words: Words::in_language("en").into(),
                upscaling: Upscaling::Running(up, mode),
                fsr: fsr.map(str::to_owned),
                custom,
                ..Sample::default()
            };
            upscaling(&s).unwrap().value
        };
        assert_eq!(value(Upscaler::Dlss, 0, None, None), "DLAA");
        assert_eq!(value(Upscaler::Dlss, 1, None, None), "DLSS Quality");
        assert_eq!(value(Upscaler::Dlss, 5, None, Some(62)), "DLSS 62%");
        assert_eq!(value(Upscaler::Fsr, 3, Some("4.0.2"), None), "FSR 4 Performance");
        assert_eq!(value(Upscaler::Fsr, 0, Some("3.1.5"), None), "FSR 3.1 Native AA");
        assert_eq!(value(Upscaler::Fsr, 2, None, None), "FSR Balanced");
        assert_eq!(value(Upscaler::Xess, 4, None, None), "XeSS Ultra performance");
    }

    const REFLEX: InUse = InUse { by: By::Maker(Row::Reflex), boost: false };

    #[test]
    fn the_foot_drops_what_it_does_not_know() {
        let mut s = sample(State::Generation);
        let full = foot(&s, Some(&given::info(State::Generation)), "1.3.0");
        assert_eq!(full, ["Indica 1.3.0", "Series X", "Ryzen 7 7800X3D", "GeForce RTX 5070 Ti", "driver 621.14", "low latency"]);
        s.ray_tracing = false;
        s.low_latency = Some(REFLEX);
        assert_eq!(foot(&s, None, "1.3.0"), ["Indica 1.3.0", "Series X", "Reflex", "ray tracing off"]);
        assert_eq!(played(&s), "0:42 played");
    }

    #[test]
    fn the_last_line_keeps_what_a_player_looks_for() {
        let mut s = sample(State::Generation);
        let full = Foot::of(&s, Some(&given::info(State::Generation)), "1.3.0");
        assert_eq!((full.release.as_str(), full.about), ("1.3.0", ["Series X", "low latency"].map(str::to_owned).to_vec()));
        assert_eq!(full.machine, ["Ryzen 7 7800X3D", "RTX 5070 Ti"]);
        s.ray_tracing = false;
        s.low_latency = Some(REFLEX);
        let bare = Foot::of(&s, None, "1.3.0");
        assert_eq!(bare.about, ["Series X", "Reflex", "ray tracing off"]);
        assert!(bare.machine.is_empty());
        for (card, said) in [
            ("GeForce GTX 1080 Ti", "GTX 1080 Ti"),
            ("Radeon RX 9070 XT", "RX 9070 XT"),
            ("Radeon 780M", "Radeon 780M"),
            ("Arc A770", "Arc A770"),
            ("GeForce MX550", "GeForce MX550"),
        ] {
            assert_eq!(model(card), said);
        }
    }

    fn said_twice(parts: &[String]) -> Option<String> {
        let mut words: Vec<String> = parts.iter().flat_map(|part| part.split_whitespace()).map(str::to_lowercase).collect();
        words.retain(|word| word.chars().count() > 2);
        words.sort();
        words.windows(2).find(|pair| pair[0] == pair[1]).map(|pair| pair[0].clone())
    }

    #[test]
    fn no_word_comes_twice_on_the_last_line() {
        assert_eq!(said_twice(&["Indica 1.4.2", "Series X", "Indica"].map(str::to_owned)).as_deref(), Some("indica"));
        let maker = |row, boost| Some(InUse { by: By::Maker(row), boost });
        let waits = [
            None,
            Some(InUse { by: By::Coroq, boost: false }),
            maker(Row::Reflex, false),
            maker(Row::Reflex, true),
            maker(Row::AntiLag, false),
            maker(Row::Xell, false),
        ];
        for (code, _) in LOCALES {
            for state in State::ALL {
                let (given, info) = (given::sample(state, Words::in_language(code)), given::info(state));
                for low_latency in waits {
                    for (console, ray_tracing) in [(Console::SeriesX, true), (Console::SeriesS, true), (Console::SeriesX, false)] {
                        let s = Sample { low_latency, console, ray_tracing, ..given.clone() };
                        let line = Foot::of(&s, Some(&info), "1.4.2");
                        let drawn = [vec![format!("Indica {}", line.release)], line.about, line.machine].concat();
                        for mut parts in [drawn, foot(&s, Some(&info), "1.4.2")] {
                            parts.push(played(&s));
                            assert_eq!(said_twice(&parts), None, "{code}: {parts:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_release_name_is_taken_only_when_it_is_one() {
        assert_eq!(release(Some(" 1.3.0-rc.1 ")), "1.3.0 RC.1");
        for wrong in [None, Some(""), Some("next"), Some("1.3.0 beta"), Some("1.3.0\u{b7}x")] {
            assert_eq!(release(wrong), coroq_base::DISPLAY_VERSION, "{wrong:?}");
        }
    }

    #[test]
    fn no_blank_is_left_in_a_sentence_in_any_language() {
        for (code, _) in LOCALES {
            for state in State::ALL {
                let s = given::sample(state, Words::in_language(code));
                let mut said = vec![played(&s)];
                said.extend(note(&s).map(|n| n.text));
                said.extend(path(&s).into_iter().flat_map(|step| [step.value, step.name]));
                said.extend(foot(&s, Some(&given::info(state)), "1.3.0"));
                assert!(said.iter().all(|text| !text.is_empty() && !text.contains('{')), "{code} {state:?}: {said:?}");
            }
        }
    }
}
