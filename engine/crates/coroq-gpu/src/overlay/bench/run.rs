// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use coroq_telemetry::frame_file::Picture;

pub const NS: i64 = 1_000_000_000;

pub fn to_ns(ticks: i64, hz: i64) -> i64 {
    if hz <= 0 {
        return 0;
    }
    (i128::from(ticks) * i128::from(NS) / i128::from(hz)) as i64
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: String,
    pub name: String,
    pub ns: i64,
}

const BEFORE_A_FLIGHT: i64 = 14 * NS;

impl Event {
    pub fn flight_from(&self) -> Option<i64> {
        match (self.kind.as_str(), self.name.as_str()) {
            ("phase", "warmup") => Some(self.ns + BEFORE_A_FLIGHT),
            ("phase", "flight") => Some(self.ns),
            _ => None,
        }
    }
}

pub fn event(line: &str) -> Option<Event> {
    let kind = string_field(line, "event")?;
    let name = string_field(line, "name")?;
    let (ticks, hz) = (int_field(line, "qpc_ticks")?, int_field(line, "qpc_hz")?);
    (ticks > 0 && hz > 0).then(|| Event { kind, name, ns: to_ns(ticks, hz) })
}

fn after_key(line: &str, key: &str) -> Option<usize> {
    let quoted = format!("\"{key}\"");
    let at = line.find(&quoted)? + quoted.len();
    let rest = &line[at..];
    let colon = rest.find(|c: char| !c.is_whitespace())?;
    if !rest[colon..].starts_with(':') {
        return None;
    }
    let skip = rest[colon + 1..].find(|c: char| !c.is_whitespace())?;
    Some(at + colon + 1 + skip)
}

fn string_field(line: &str, key: &str) -> Option<String> {
    let at = after_key(line, key)?;
    let rest = line[at..].strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => out.push(match chars.next()? {
                'u' => {
                    let code = u32::from_str_radix(chars.as_str().get(..4)?, 16).ok()?;
                    chars.nth(3);
                    char::from_u32(code)?
                }
                c => c,
            }),
            c => out.push(c),
        }
    }
    None
}

pub fn int_field(line: &str, key: &str) -> Option<i64> {
    let at = after_key(line, key)?;
    let rest = &line[at..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '-')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Loading,
    Warmup,
    Flight,
    Night,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass {
    pub zone: usize,
    pub warmup: bool,
    pub round: usize,
    pub seconds: f64,
}

pub type Window = (usize, i64, i64, usize);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Times {
    pub start_ns: i64,
    pub load: f64,
    pub pass: f64,
    pub exit: f64,
}

pub const PASS_SECONDS: f64 = 20.6;

pub fn times(text: &str) -> Option<Times> {
    Some(Times {
        start_ns: int_field(text, "start_qpc_ns")?,
        load: float_field(text, "load_seconds")?,
        pass: float_field(text, "pass_seconds")?,
        exit: float_field(text, "exit_seconds").unwrap_or(0.0),
    })
}

pub fn plan(text: &str) -> Option<Vec<(usize, bool, usize)>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("\"zone\"") {
        let object = &rest[at..];
        let end = object.find('}').unwrap_or(object.len());
        let one = &object[..end];
        let zone = usize::try_from(int_field(one, "zone")?).ok().filter(|&z| z >= 1)?;
        let warmup = bool_field(one, "warmup").unwrap_or(false);
        let round = if warmup { 0 } else { int_field(one, "round").and_then(|r| usize::try_from(r).ok()).filter(|&r| r >= 1).unwrap_or(1) };
        out.push((zone, warmup, round));
        rest = &object[end.min(object.len())..];
        if end == 0 {
            break;
        }
    }
    (!out.is_empty()).then_some(out)
}

pub fn compare(text: &str) -> Option<(usize, usize)> {
    let configs = usize::try_from(int_field(text, "configs")?).ok().filter(|n| (2..=4).contains(n))?;
    let config = usize::try_from(int_field(text, "config")?).ok().filter(|&k| (1..=configs).contains(&k))?;
    Some((config, configs))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub day_then_night: bool,
}

pub fn places(text: &str) -> Vec<Arc<Place>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("\"place\"") {
        let object = &rest[at..];
        let one = &object[..object.find('}').unwrap_or(object.len())];
        let Some(name) = string_field(one, "place").filter(|name| !name.is_empty()) else { return Vec::new() };
        out.push(Arc::new(Place { name, day_then_night: bool_field(one, "day_then_night").unwrap_or(false) }));
        rest = &object[one.len()..];
    }
    out
}

fn float_field(line: &str, key: &str) -> Option<f64> {
    let at = after_key(line, key)?;
    let rest = &line[at..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn bool_field(line: &str, key: &str) -> Option<bool> {
    let rest = &line[after_key(line, key)?..];
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

#[derive(Debug)]
pub struct Run {
    pub passes: Vec<Pass>,
    pub times: Option<Times>,
    pub zones: usize,
    pub rounds: usize,
    pub events: usize,
    pub anchored: bool,
    pub pass: usize,
    pub zone: usize,
    pub warmup_pass: bool,
    pub round: usize,
    pub phase: Phase,
    left_phase: &'static str,
    since: i64,
    pub windows: Vec<Window>,
    open: Option<(usize, i64, usize)>,
    pub finished: Option<i64>,
    pub failed: bool,
}

impl Run {
    pub fn new(passes: Vec<Pass>, times: Option<Times>) -> Run {
        let zones = passes.iter().map(|p| p.zone).max().unwrap_or(0);
        let rounds = passes.iter().filter(|p| !p.warmup).map(|p| p.round).max().unwrap_or(1).max(1);
        Run {
            passes,
            times,
            zones,
            rounds,
            events: 0,
            anchored: false,
            pass: 0,
            zone: 0,
            warmup_pass: false,
            round: 0,
            phase: Phase::Loading,
            left_phase: "",
            since: 0,
            windows: Vec::new(),
            open: None,
            finished: None,
            failed: false,
        }
    }

    pub fn measured(&self) -> usize {
        self.passes.iter().filter(|p| !p.warmup).count()
    }

    pub fn push(&mut self, e: &Event) {
        self.events += 1;
        match (e.kind.as_str(), e.name.as_str()) {
            ("anchor", _) => self.anchored = true,
            ("pass", n) => {
                if let Ok(n) = n.parse::<usize>() {
                    self.anchored = true;
                    self.pass = n;
                    let planned = self.passes.get(n.wrapping_sub(1)).copied();
                    self.zone = planned.map_or(n, |p| p.zone);
                    self.warmup_pass = planned.is_some_and(|p| p.warmup);
                    self.round = planned.map_or(1, |p| p.round);
                    self.phase = Phase::Warmup;
                    (self.left_phase, self.since) = ("pass", e.ns);
                }
            }
            ("phase", "warmup") => self.phase = Phase::Warmup,
            ("phase", "flight") => {
                self.phase = Phase::Flight;
                (self.left_phase, self.since) = ("flight", e.ns);
                self.open = (!self.warmup_pass).then_some((self.zone, e.ns, self.round));
            }
            ("checkpoint", "half") => self.phase = Phase::Night,
            ("finish", "flyover") => {
                (self.left_phase, self.since) = ("done", e.ns);
                if let Some((zone, start, round)) = self.open.take() {
                    self.windows.push((zone, start, e.ns, round));
                }
            }
            ("finish", "session") => {
                self.phase = Phase::Done;
                self.finished = Some(e.ns);
            }
            ("error", _) => {
                self.failed = true;
                self.phase = Phase::Done;
            }
            _ => {}
        }
    }

    fn pass_seconds(&self) -> f64 {
        self.times.map_or(PASS_SECONDS, |t| t.pass)
    }

    fn after(&self, from: usize) -> f64 {
        self.passes.get(from..).map_or(0.0, |rest| rest.iter().map(|p| self.pass_seconds() + p.seconds).sum())
    }

    pub fn total(&self) -> f64 {
        self.times.map_or(0.0, |t| t.load) + self.after(0)
    }

    pub fn seconds_left(&self, now: i64) -> Option<f64> {
        if self.finished.is_some() {
            return Some(0.0);
        }
        if self.failed {
            return None;
        }
        let elapsed = |since: i64| (now - since) as f64 / NS as f64;
        if self.pass == 0 {
            let t = self.times?;
            return Some((t.load - elapsed(t.start_ns)).max(0.0) + self.after(0));
        }
        let current = self.passes.get(self.pass - 1)?;
        let here = match self.left_phase {
            "pass" => (self.pass_seconds() - elapsed(self.since)).max(0.0) + current.seconds,
            "flight" => (current.seconds - elapsed(self.since)).max(0.0),
            _ => 0.0,
        };
        Some(here + self.after(self.pass))
    }

    pub fn flown(&self) -> bool {
        self.measured() > 0 && self.windows.len() >= self.measured()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub ticks: i64,
    pub chain: u32,
    pub picture: Picture,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    pub samples: usize,
    pub fps: f64,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub displayed: Option<f64>,
    pub low1: Option<f64>,
    pub low01: Option<f64>,
    pub generated: bool,
    pub flow: Option<f64>,
}

fn summarize(ms: &[f64]) -> Option<Stats> {
    if ms.is_empty() {
        return None;
    }
    let mut s = ms.to_vec();
    s.sort_by(f64::total_cmp);
    let pick = |f: f64| s[((f * s.len() as f64).ceil() as usize).max(1) - 1];
    let sum: f64 = s.iter().sum();
    let low = |denom: usize| {
        let n = s.len().div_ceil(denom);
        (s.len() >= denom).then(|| 1000.0 * n as f64 / s[s.len() - n..].iter().sum::<f64>())
    };
    Some(Stats {
        samples: s.len(),
        fps: 1000.0 * s.len() as f64 / sum,
        p50: pick(0.50),
        p95: pick(0.95),
        p99: pick(0.99),
        displayed: None,
        low1: low(100),
        low01: low(1000),
        generated: false,
        flow: None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    pub complete: bool,
    pub overall: Option<Stats>,
    pub zones: Vec<Option<Stats>>,
    pub fps_of_zones: Option<f64>,
    pub series: Option<Series>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Series {
    pub rounds: usize,
    pub done: usize,
    pub fps: f64,
    pub spread: Option<f64>,
}

impl Results {
    pub fn said(&self) -> Option<String> {
        let all = self.overall?;
        let rate = match (self.series, self.fps_of_zones) {
            (Some(series), _) => format!("{:.2} fps (mean of {} of {} runs)", series.fps, series.done, series.rounds),
            (None, Some(mean)) => {
                let flown: Vec<_> = (1..).zip(&self.zones).filter(|(_, zone)| zone.is_some()).map(|(n, _)| n.to_string()).collect();
                format!("{mean:.2} fps (mean of zones {}), {:.2} fps over all their frames", flown.join(", "), all.fps)
            }
            (None, None) => format!("{:.2} fps over all the frames", all.fps),
        };
        Some(format!(
            "{rate}, p95 {:.2} ms, p99 {:.2} ms, {} frames; slowest zone {:?}",
            all.p95,
            all.p99,
            all.samples,
            self.slowest()
        ))
    }

    pub fn slowest(&self) -> Option<(usize, f64)> {
        self.zones
            .iter()
            .enumerate()
            .filter_map(|(i, z)| z.map(|z| (i + 1, z.fps)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

pub fn compute(run: &Run, frames: &[Frame], hz: i64) -> Results {
    compute_over(run, &run.windows, run.measured(), frames, hz)
}

fn compute_over(run: &Run, windows: &[Window], measured: usize, frames: &[Frame], hz: i64) -> Results {
    let complete = run.finished.is_some() && windows.len() == measured;
    let mut results = Results { complete, overall: None, zones: Vec::new(), fps_of_zones: None, series: None };
    if windows.is_empty() || hz <= 0 {
        return results;
    }
    let mut generated = std::collections::HashSet::new();
    let mut shown: HashMap<u32, HashMap<usize, usize>> = HashMap::new();
    let mut flow: HashMap<u32, HashMap<usize, usize>> = HashMap::new();
    let mut by_chain: HashMap<u32, HashMap<usize, Vec<f64>>> = HashMap::new();
    let mut last: HashMap<u32, (i64, usize)> = HashMap::new();
    for f in frames {
        let ns = to_ns(f.ticks, hz);
        let Some(&(zone, _, _, _)) = windows.iter().find(|w| w.1 <= ns && ns < w.2) else {
            if f.picture != Picture::Generated {
                last.remove(&f.chain);
            }
            continue;
        };
        *shown.entry(f.chain).or_default().entry(zone).or_default() += 1;
        match f.picture {
            Picture::Generated => {
                generated.insert((f.chain, zone));
                continue;
            }
            Picture::Middle => *flow.entry(f.chain).or_default().entry(zone).or_default() += 1,
            Picture::Title => {}
        }
        if let Some(&(ticks, z)) = last.get(&f.chain)
            && z == zone
            && f.ticks > ticks
        {
            by_chain.entry(f.chain).or_default().entry(zone).or_default().push((f.ticks - ticks) as f64 * 1000.0 / hz as f64);
        }
        last.insert(f.chain, (f.ticks, zone));
    }
    let Some((&top, main)) = by_chain.iter().max_by_key(|(c, z)| (z.values().map(Vec::len).sum::<usize>(), std::cmp::Reverse(**c))) else {
        return results;
    };
    let rate = |of: &HashMap<u32, HashMap<usize, usize>>, chain: u32, zones: &[&Window]| {
        let pictures = of.get(&chain);
        let seconds: f64 = zones.iter().map(|w| (w.2 - w.1) as f64 / 1e9).sum();
        let n: usize = zones.iter().map(|w| pictures.and_then(|p| p.get(&w.0)).copied().unwrap_or(0)).sum();
        (seconds > 0.0 && n > 0).then(|| n as f64 / seconds)
    };
    let all: Vec<f64> = {
        let mut keys: Vec<&usize> = main.keys().collect();
        keys.sort();
        keys.into_iter().flat_map(|k| main[k].iter().copied()).collect()
    };
    results.overall = summarize(&all).map(|mut o| {
        o.generated = generated.iter().any(|&(chain, _)| chain == top);
        let zones: Vec<_> = windows.iter().collect();
        [o.displayed, o.flow] = [&shown, &flow].map(|of| rate(of, top, &zones));
        o
    });
    for i in 1..=run.zones {
        let z = main.get(&i).and_then(|l| summarize(l)).map(|mut z| {
            z.generated = generated.contains(&(top, i));
            let zones: Vec<_> = windows.iter().filter(|w| w.0 == i).collect();
            [z.displayed, z.flow] = [&shown, &flow].map(|of| rate(of, top, &zones));
            z
        });
        results.zones.push(z);
    }
    let asked: BTreeSet<usize> = run.passes.iter().filter(|p| !p.warmup).map(|p| p.zone).collect();
    let flown: Option<Vec<f64>> = asked.iter().map(|&zone| results.zones.get(zone.checked_sub(1)?)?.map(|z| z.fps)).collect();
    results.fps_of_zones = flown.filter(|rates| !rates.is_empty()).map(|rates| rates.iter().sum::<f64>() / rates.len() as f64);
    results
}

pub fn compute_series(run: &Run, frames: &[Frame], hz: i64) -> Results {
    let mut all = compute(run, frames, hz);
    if run.rounds <= 1 {
        return all;
    }
    let each: Vec<Results> = (1..=run.rounds)
        .map(|k| {
            let windows: Vec<Window> = run.windows.iter().copied().filter(|w| w.3 == k).collect();
            let measured = run.passes.iter().filter(|p| !p.warmup && p.round == k).count();
            compute_over(run, &windows, measured, frames, hz)
        })
        .collect();
    let done: Vec<Stats> = each.iter().filter(|r| r.complete).filter_map(|r| r.overall).collect();
    if done.is_empty() {
        return all;
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let of = |f: fn(&Stats) -> f64| mean(&done.iter().map(f).collect::<Vec<_>>());
    let lows = |v: &[Stats], pick: fn(&Stats) -> Option<f64>| {
        v.iter()
            .map(pick)
            .collect::<Option<Vec<_>>>()
            .map(|rates| mean(&rates))
    };
    let fps: Vec<f64> = done.iter().map(|s| s.fps).collect();
    let m = mean(&fps);
    let spread = (fps.len() >= 2).then(|| (fps.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (fps.len() - 1) as f64).sqrt());
    let shown: Vec<f64> = done.iter().filter_map(|s| s.displayed).collect();
    let flow = |v: &[Stats]| v.iter().any(|s| s.flow.is_some()).then(|| mean(&v.iter().map(|s| s.flow.unwrap_or(0.0)).collect::<Vec<_>>()));
    all.overall = Some(Stats {
        samples: done.iter().map(|s| s.samples).sum(),
        low1: lows(&done, |s| s.low1),
        low01: lows(&done, |s| s.low01),
        generated: done.iter().any(|s| s.generated),
        fps: m,
        p50: of(|s| s.p50),
        p95: of(|s| s.p95),
        p99: of(|s| s.p99),
        displayed: (!shown.is_empty()).then(|| mean(&shown)),
        flow: flow(&done),
    });
    all.zones = (0..run.zones)
        .map(|i| {
            let z: Vec<Stats> = each.iter().filter(|r| r.complete).filter_map(|r| r.zones.get(i).copied().flatten()).collect();
            (!z.is_empty()).then(|| {
                let of = |f: fn(&Stats) -> f64| mean(&z.iter().map(f).collect::<Vec<_>>());
                let shown: Vec<f64> = z.iter().filter_map(|s| s.displayed).collect();
                Stats {
                    samples: z.iter().map(|s| s.samples).sum(),
                    low1: lows(&z, |s| s.low1),
                    low01: lows(&z, |s| s.low01),
                    generated: z.iter().any(|s| s.generated),
                    fps: of(|s| s.fps),
                    p50: of(|s| s.p50),
                    p95: of(|s| s.p95),
                    p99: of(|s| s.p99),
                    displayed: (!shown.is_empty()).then(|| mean(&shown)),
                    flow: flow(&z),
                }
            })
        })
        .collect();
    all.complete = all.complete && done.len() == run.rounds;
    all.series = Some(Series { rounds: run.rounds, done: done.len(), fps: m, spread });
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ: i64 = 10_000_000;

    #[test]
    fn the_places_of_a_route_come_from_its_plan() {
        let text = r#"{"format":"coroq-virage-plan","rounds":1,"passes":[{"zone":2,"warmup":false,"round":1}],"route":{"name":"virage-reference",
            "places":[{"place":"Route des îles","day_then_night":true},{"place":"L\u0027île \"nord\"","day_then_night":false}],
            "parts":[{"part":"island-road","seconds":60}]}}"#;
        let named = |name: &str, day_then_night: bool| Arc::new(Place { name: name.to_owned(), day_then_night });
        assert_eq!(places(text), [named("Route des îles", true), named("L'île \"nord\"", false)]);
        assert_eq!(plan(text), Some(vec![(2, false, 1)]));
        assert!(places(r#"{"route":{"name":"virage-reference-1"}}"#).is_empty());
        assert!(places(r#"{"places":[{"place":"Côte"},{"place":""}]}"#).is_empty());
        assert!(places(r#"{"places":[{"place":"Côte"},{"place":"\u00"}]}"#).is_empty());
    }

    fn flown() -> Run {
        let mut run = Run::new(vec![Pass { zone: 1, warmup: false, round: 1, seconds: 60.0 }], None);
        for (kind, name, seconds) in [("pass", "1", 0), ("phase", "flight", 10), ("finish", "flyover", 70), ("finish", "session", 71)] {
            run.push(&Event { kind: kind.to_owned(), name: name.to_owned(), ns: seconds * NS });
        }
        run
    }

    fn frames(generated: i64) -> Vec<Frame> {
        let of = |g: i64| if g > 0 { Picture::Generated } else { Picture::Title };
        (0..2_000i64)
            .flat_map(|k| (0..=generated).map(move |g| Frame { ticks: 10 * HZ + k * HZ / 40 + g, chain: 0, picture: of(g) }))
            .collect()
    }

    fn with_flow(late: i64) -> Vec<Frame> {
        (0..2_000i64)
            .flat_map(|k| {
                let (at, after) = (10 * HZ + k * HZ / 40, HZ / 80 + if k % 20 == 7 { late } else { 0 });
                [(at, Picture::Title), (at + after, Picture::Middle)].map(|(ticks, picture)| Frame { ticks, chain: 0, picture })
            })
            .collect()
    }

    #[test]
    fn the_extra_rendered_frames_count_as_rendered_and_a_late_one_lowers_the_slowest() {
        let run = flown();
        let [even, late] = [0, HZ / 200].map(|late| compute(&run, &with_flow(late), HZ).overall.unwrap());
        for stats in [even, late] {
            assert!((stats.fps - 80.0).abs() < 0.1 && !stats.generated, "{stats:?}");
            assert!((stats.flow.unwrap() - 2_000.0 / 60.0).abs() < 1e-6, "{stats:?}");
            assert_eq!(stats.displayed, stats.flow.map(|flow| 2.0 * flow));
        }
        assert!((even.low1.unwrap() - 80.0).abs() < 0.1 && late.low1.unwrap() < 60.0, "{even:?} {late:?}");
        assert_eq!(compute(&run, &frames(1), HZ).overall.unwrap().flow, None);
    }

    const PARTS: [(usize, i64, i64); 3] = [(2, 60, 160_000), (3, 60, 200_000), (6, 172, 250_000)];

    fn some_zones(rounds: usize, empty: Option<usize>) -> Results {
        let passes = (1..=rounds).flat_map(|round| PARTS.map(|(zone, seconds, _)| Pass { zone, warmup: false, round, seconds: seconds as f64 }));
        let mut run = Run::new(passes.collect(), None);
        let (mut at, mut frames) = (0, Vec::new());
        for (pass, (zone, seconds, step)) in (0..rounds).flat_map(|_| PARTS).enumerate() {
            let flight = at + 10;
            at = flight + seconds;
            for (kind, name, second) in [("pass", (pass + 1).to_string(), flight - 10), ("phase", "flight".to_owned(), flight), ("finish", "flyover".to_owned(), at)] {
                run.push(&Event { kind: kind.to_owned(), name, ns: second * NS });
            }
            let ticks = (flight * HZ..at * HZ).step_by(step as usize).filter(|_| empty != Some(zone));
            frames.extend(ticks.map(|ticks| Frame { ticks, chain: 0, picture: Picture::Title }));
        }
        run.push(&Event { kind: "finish".to_owned(), name: "session".to_owned(), ns: at * NS });
        compute_series(&run, &frames, HZ)
    }

    #[test]
    fn the_mean_of_the_zones_is_the_one_of_those_asked_for() {
        let some = some_zones(1, None);
        assert!(some.complete && some.zones.len() == 6 && some.zones.iter().flatten().count() == 3, "{some:?}");
        assert!((some.overall.unwrap().fps - 46.68).abs() < 0.01, "{some:?}");
        assert!(some.fps_of_zones.is_some_and(|mean| (mean - 152.5 / 3.0).abs() < 1e-6), "{:?}", some.fps_of_zones);
        assert!(some.said().unwrap().starts_with("50.83 fps (mean of zones 2, 3, 6), 46.68 fps over all their frames, p95 "), "{:?}", some.said());
    }

    #[test]
    fn a_rate_over_all_the_frames_is_never_called_a_mean_of_the_zones() {
        let short = some_zones(1, Some(3));
        assert_eq!(short.fps_of_zones, None);
        assert!(short.said().unwrap().starts_with("45.82 fps over all the frames, p95 "), "{:?}", short.said());
        let twice = some_zones(2, None);
        assert!(twice.said().unwrap().starts_with("46.68 fps (mean of 2 of 2 runs), p95 "), "{:?}", twice.said());
    }

    #[test]
    fn the_wait_before_a_flight_counts_down_to_it() {
        let from = |kind: &str, name: &str| Event { kind: kind.to_owned(), name: name.to_owned(), ns: 100 * NS }.flight_from();
        assert_eq!(from("phase", "warmup"), Some(114 * NS));
        assert_eq!(from("phase", "flight"), Some(100 * NS));
        assert_eq!((from("finish", "flyover"), from("setup", "teleport")), (None, None));
    }

    #[test]
    fn a_generators_pictures_count_as_displayed_and_leave_the_frame_times_alone() {
        let run = flown();
        let [plain, twice, four] = [0, 1, 3].map(|generated| compute(&run, &frames(generated), HZ).overall.unwrap());
        assert!((plain.fps - 40.0).abs() < 1e-6 && !plain.generated && twice.generated);
        for (stats, times) in [(plain, 1.0), (twice, 2.0), (four, 4.0)] {
            assert_eq!((stats.fps, stats.low1, stats.p99, stats.samples), (plain.fps, plain.low1, plain.p99, plain.samples));
            assert!((stats.displayed.unwrap() - times * plain.displayed.unwrap()).abs() < 1e-6);
        }
    }
}
