// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::time::Duration;

use super::super::latency::{self, Latency};
use super::super::limiter::Limit;
use super::super::perf::Timing;
use super::super::upscaling::{For, Upscaling};
use super::extra::{self, Extra};
use super::pacing::Summary;
use super::system::{Info, Sample, Upscaler};
pub(crate) use super::ui::View;
use super::words::Words;
use crate::device::console::Console;
use crate::memory::card_budget::Source;
use crate::memory::card_budget::pressure::Warning;
use crate::memory::host_pools::Pool;
use crate::presentation::framegen::automatic::Reason;
use crate::presentation::framegen::dlssfg::Generator;
use crate::presentation::low_latency::{By, InUse, Row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Generation,
    Limit,
    Processor,
    Shaders,
    Suspended,
    Paused,
    Full,
    Unknown,
    Wide,
    TurnedOff,
    Extra,
    ExtraKept,
    ExtraGenerated,
    ExtraWide,
    ExtraAside,
    Traced,
}

impl State {
    pub const ALL: [State; 16] = [
        State::Generation,
        State::Limit,
        State::Processor,
        State::Shaders,
        State::Suspended,
        State::Paused,
        State::Full,
        State::Unknown,
        State::Wide,
        State::TurnedOff,
        State::Extra,
        State::ExtraKept,
        State::ExtraGenerated,
        State::ExtraWide,
        State::ExtraAside,
        State::Traced,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            State::Generation => "generation",
            State::Limit => "limit",
            State::Processor => "processor",
            State::Shaders => "shaders",
            State::Suspended => "suspended",
            State::Paused => "paused",
            State::Full => "full",
            State::Unknown => "unknown",
            State::Wide => "wide",
            State::TurnedOff => "turned-off",
            State::Extra => "extra",
            State::ExtraKept => "extra-kept",
            State::ExtraGenerated => "extra-generated",
            State::ExtraWide => "extra-wide",
            State::ExtraAside => "extra-aside",
            State::Traced => "traced",
        }
    }

    pub fn of_word(word: &str) -> Option<State> {
        State::ALL.into_iter().find(|state| state.word() == word)
    }

    fn small_card(self) -> bool {
        matches!(self, State::Processor | State::Full)
    }
}

fn gib(size: f64) -> u64 {
    (size * f64::from(1u32 << 30)) as u64
}

fn pacing(lows: [f32; 2], max_ms: f32, hitches: u32) -> Option<Summary> {
    let [low1, low01] = lows.map(Some);
    Some(Summary { frames: 1200, seconds: 10.0, low1, low01, max_ms, hitches, ..Summary::default() })
}

fn timing(fps: f32, frame_ms: f32, cpu_ms: f32, gpu_ms: f32) -> Timing {
    let latency = latency::on().then_some(Latency { ms: frame_ms + gpu_ms, estimated: false });
    Timing { fps, displayed: fps, frame_ms, cpu_ms: Some(cpu_ms), gpu_ms: Some(gpu_ms), latency, ..Timing::default() }
}

fn large_card(words: Words) -> Sample {
    Sample {
        words: words.into(),
        timing: Timing {
            displayed: 128.0,
            neural_ms: Some(3.4),
            generation_ms: Some(2.6),
            ..timing(43.0, 23.2, 6.4, 21.8)
        },
        pacing: pacing([96.0, 71.0].map(|low| low * 43.0 / 128.0), 31.4, 0),
        limit: Some(Limit::Gpu),
        vram: Some((gib(9.4), gib(15.2))),
        vram_source: Some(Source::Dxgi),
        vram_capacity: gib(16.0),
        vram_cache: gib(1.0),
        pools: vec![
            (Some(Pool::Streamed), gib(6.1)),
            (Some(Pool::RayTracing), gib(1.2)),
            (Some(Pool::AliasPool), gib(0.8)),
            (None, gib(0.6)),
        ],
        ram: Some((gib(21.6), gib(31.0))),
        own_ram: Some(gib(11.8)),
        cpu_total: Some(38.0),
        cpu_busiest: Some(71.0),
        gpu_busy: Some(97),
        gpu_temp: Some(64),
        gpu_clock: Some(2760),
        gpu_power: Some(288.0),
        upscaling: Upscaling::Running(Upscaler::Dlss, 3),
        render: Some(([1280, 720, 2560, 1440], false)),
        dlss5: Some(0.75),
        output: Some([2560, 1440]),
        generating: Some((Generator::Dlss, 2)),
        fewer: None,
        refresh_hz: Some(144),
        low_latency: Some(InUse { by: By::Coroq, boost: false }),
        ray_tracing: true,
        scene: true,
        played: Duration::from_secs(42 * 60),
        ..Sample::default()
    }
}

fn small_card(words: Words) -> Sample {
    Sample {
        timing: timing(47.0, 21.3, 20.6, 12.9),
        pacing: pacing([31.0, 18.0], 54.2, 3),
        limit: Some(Limit::Cpu),
        vram: Some((gib(7.4), gib(7.9))),
        vram_capacity: gib(8.0),
        vram_cache: gib(0.2),
        warning: Some(Warning::CardFull),
        pools: vec![(Some(Pool::Streamed), gib(4.6)), (Some(Pool::RayTracing), gib(1.1)), (None, gib(0.1))],
        ram: Some((gib(12.5), gib(16.0))),
        own_ram: Some(gib(8.9)),
        cpu_total: Some(61.0),
        cpu_busiest: Some(99.0),
        gpu_busy: Some(63),
        gpu_temp: Some(71),
        gpu_clock: Some(2410),
        gpu_power: Some(164.0),
        upscaling: Upscaling::Running(Upscaler::Fsr, 3),
        fsr: Some("4.0.2".to_owned()),
        render: Some(([960, 540, 1920, 1080], false)),
        dlss5: None,
        output: Some([1920, 1080]),
        generating: None,
        fewer: None,
        refresh_hz: Some(60),
        low_latency: None,
        console: Console::SeriesS,
        played: Duration::from_secs(67 * 60),
        ..large_card(words)
    }
}

fn kept(words: &Words) -> Option<Extra> {
    Some(Extra::Kept(extra::away(words).unwrap_or_else(|| words.extra.unseen.clone())))
}

pub(crate) fn sample(state: State, words: Words) -> Sample {
    if state == State::ExtraAside {
        let s = sample(State::Wide, words);
        return Sample { extra: kept(&s.words), ..s };
    }
    if state.small_card() {
        let s = small_card(words);
        return match state {
            State::Full => Sample { vram: Some((gib(8.0), gib(7.9))), warning: Some(Warning::OverBudget), ..s },
            _ => s,
        };
    }
    let s = large_card(words);
    match state {
        State::Generation | State::Processor | State::Full | State::ExtraAside => s,
        State::Limit => Sample {
            timing: timing(60.0, 16.7, 7.1, 11.2),
            pacing: pacing([58.0, 55.0], 18.9, 0),
            limit: Some(Limit::FrameCap),
            cap: Some(60),
            interval_ms: Some(1000.0 / 60.0),
            vram: Some((gib(6.6), gib(15.2))),
            generating: None,
            fewer: None,
            ..s
        },
        State::Shaders => Sample {
            timing: timing(71.0, 14.1, 13.2, 8.0),
            pacing: pacing([52.0, 34.0], 38.0, 2),
            limit: Some(Limit::Cpu),
            vram: Some((gib(8.3), gib(15.2))),
            generating: None,
            fewer: None,
            making: Some(12),
            ..s
        },
        State::Suspended => Sample {
            timing: timing(27.0, 37.0, 9.8, 35.1),
            pacing: pacing([22.0, 17.0], 61.0, 4),
            generating: None,
            fewer: None,
            fg_suspended: Some(Reason::LowBase),
            ..s
        },
        State::Paused => Sample {
            timing: timing(47.0, 21.3, 9.8, 20.4),
            pacing: pacing([41.0, 36.0], 27.4, 0),
            generating: None,
            fewer: None,
            fg_waits: true,
            ..s
        },
        State::Traced => Sample {
            timing: timing(59.0, 16.8, 7.4, 16.6),
            pacing: pacing([44.0, 37.0], 26.8, 0),
            generating: None,
            fewer: None,
            slower: Some(crate::host::Slower::Traced),
            ..s
        },
        State::Unknown => Sample {
            timing: Timing { gpu_ms: None, latency: None, ..timing(60.0, 16.7, 7.1, 0.0) },
            pacing: pacing([58.0, 55.0], 18.9, 0),
            limit: Some(Limit::Unknown),
            vram: None,
            cpu_busiest: None,
            gpu_busy: None,
            gpu_clock: None,
            gpu_power: None,
            upscaling: Upscaling::Off,
            render: None,
            dlss5: None,
            generating: None,
            fewer: None,
            ..s
        },
        State::Wide => Sample {
            timing: Timing {
                displayed: 244.0,
                neural_ms: Some(1.4),
                generation_ms: Some(1.1),
                latency: latency::on().then_some(Latency { ms: 128.0, estimated: true }),
                ..timing(122.0, 8.2, 7.8, 8.1)
            },
            pacing: pacing([101.0, 74.0], 131.4, 12),
            vram: Some((gib(22.6), gib(23.2))),
            vram_capacity: gib(24.0),
            vram_cache: gib(4.2),
            pools: vec![(Some(Pool::Streamed), gib(14.6)), (Some(Pool::RayTracing), gib(3.2)), (Some(Pool::AliasPool), gib(2.8))],
            ram: Some((gib(52.8), gib(127.0))),
            own_ram: Some(gib(24.6)),
            cpu_total: Some(100.0),
            cpu_busiest: Some(100.0),
            gpu_busy: Some(100),
            gpu_power: Some(575.0),
            upscaling: Upscaling::Running(Upscaler::Dlss, 4),
            render: Some(([1280, 720, 3840, 2160], false)),
            output: Some([3840, 2160]),
            generating: Some((Generator::Dlss, 1)),
            fewer: None,
            refresh_hz: Some(240),
            hdr10: true,
            low_latency: Some(InUse { by: By::Maker(Row::Reflex), boost: true }),
            ray_tracing: false,
            played: Duration::from_secs((12 * 60 + 34) * 60),
            ..s
        },
        State::TurnedOff => Sample {
            timing: Timing { displayed: 99.6, generation_ms: Some(1.9), ..timing(49.8, 20.1, 6.4, 19.8) },
            pacing: pacing([41.0, 33.0], 25.2, 0),
            upscaling: Upscaling::TurnedOff(Upscaler::Dlss, For::Generation),
            render: Some(([1712, 960, 2560, 1440], false)),
            dlss5: None,
            generating: Some((Generator::Dlss, 1)),
            fewer: None,
            ..s
        },
        State::Extra => Sample {
            timing: Timing { extra: 66.0, ..timing(132.0, 7.6, 5.2, 7.4) },
            extra: Some(Extra::Drawn),
            pacing: pacing([104.0, 88.0], 12.4, 0),
            dlss5: None,
            generating: None,
            fewer: None,
            ..s
        },
        State::ExtraGenerated => Sample {
            timing: Timing { displayed: 160.0, extra: 40.0, generation_ms: Some(1.9), ..timing(80.0, 12.5, 5.2, 12.1) },
            extra: Some(Extra::Drawn),
            pacing: pacing([66.0, 55.0], 18.4, 0),
            dlss5: None,
            generating: Some((Generator::Dlss, 1)),
            fewer: None,
            ..s
        },
        State::ExtraKept => Sample {
            timing: timing(71.0, 14.1, 6.4, 13.8),
            extra: kept(&s.words),
            pacing: pacing([61.0, 52.0], 19.2, 0),
            dlss5: None,
            generating: None,
            fewer: None,
            ..s
        },
        State::ExtraWide => Sample {
            timing: Timing { displayed: 264.0, extra: 66.0, generation_ms: Some(1.1), ..timing(132.0, 7.6, 5.2, 7.4) },
            extra: Some(Extra::Drawn),
            pacing: pacing([104.0, 88.0], 12.4, 0),
            upscaling: Upscaling::Running(Upscaler::Dlss, 4),
            render: Some(([1280, 720, 3840, 2160], false)),
            dlss5: None,
            output: Some([3840, 2160]),
            generating: Some((Generator::Dlss, 1)),
            refresh_hz: Some(240),
            hdr10: true,
            ..s
        },
    }
}

pub(crate) fn info(state: State) -> Info {
    let [cpu, gpu, driver, os] = if state.small_card() {
        ["Ryzen 5 5600X", "Radeon RX 9060 XT", "26.12.1", ""]
    } else if state == State::Wide {
        ["Core Ultra 9 285K", "GeForce RTX 5070 Ti Laptop", "621.14", "Windows 11 26300"]
    } else {
        ["Ryzen 7 7800X3D", "GeForce RTX 5070 Ti", "621.14", ""]
    }
    .map(str::to_owned);
    Info { cpu, gpu, driver, os }
}

pub(crate) fn frames(state: State, view: View) -> VecDeque<f32> {
    let (skip, count, spikes): (usize, usize, &[usize]) = match (state, view) {
        (State::Processor | State::Full, View::Advanced) => (870, 230, &[40, 60, 120, 171, 200]),
        (_, View::Advanced) => (527, 230, &[60, 171]),
        (_, View::Band) => (759, 110, &[70]),
        (_, View::Rate) => (0, 0, &[]),
        (State::Limit | State::Unknown, View::Simple) => (131, 130, &[]),
        (State::Processor | State::Full, View::Simple) => (261, 130, &[30, 64, 101]),
        (State::Shaders, View::Simple) => (394, 130, &[95, 99, 104]),
        (_, View::Simple) => (0, 130, &[88]),
    };
    let base = match state {
        State::Generation => 22.6,
        _ => sample(state, Words::default()).timing.frame_ms,
    };
    let mut seed = 7u64;
    let mut random = || {
        seed = seed * 16_807 % 2_147_483_647;
        seed as f32 / 2_147_483_647.0
    };
    for _ in 0..skip {
        random();
    }
    (0..count)
        .map(|at| {
            let ms = base + (at as f32 / 17.0).sin() * 0.9 + random() * 1.4;
            if spikes.contains(&at) { base + 9.0 + random() * 3.0 } else { ms }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_is_found_by_its_word() {
        for state in State::ALL {
            assert_eq!(State::of_word(state.word()), Some(state));
        }
        assert_eq!(State::of_word("idle"), None);
    }

    #[test]
    fn the_given_curve_keeps_its_spikes() {
        let curve = frames(State::Generation, View::Simple);
        assert_eq!(curve.len(), 130);
        assert!(curve[88] >= 31.6 && curve.iter().filter(|&&ms| ms > 30.0).count() == 1);
    }
}
