// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, Once, OnceLock};
use std::time::Duration;

use crate::platform::KernelAdapter;

const NODE_PERFORMANCE: i32 = 61;
const ADAPTER_PERFORMANCE: i32 = 62;
const ENGINE_3D: u32 = 0;
const EVERY: Duration = Duration::from_millis(100);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NodePerformance {
    node: u32,
    physical: u32,
    frequency: u64,
    most: u64,
    most_overclocked: u64,
    voltage: u32,
    most_voltage: u32,
    most_voltage_overclocked: u32,
    transition: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AdapterPerformance {
    physical: u32,
    memory: u64,
    most_memory: u64,
    most_memory_overclocked: u64,
    memory_bandwidth: u64,
    link_bandwidth: u64,
    fan: u32,
    power: u32,
    temperature: u32,
    power_state_override: u8,
}

const _: () = assert!(size_of::<NodePerformance>() == 56 && size_of::<AdapterPerformance>() == 64);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = std::env::var("COROQ_CARD_MHZ").ok();
        let on = wanted(asked.as_deref(), super::sums());
        if on {
            tracing::info!(
                "the card's frequencies, its power and its temperature are read every {} ms on a thread of their own, a line \
                 every five seconds (COROQ_CARD_MHZ: 1 on, 0 off, with COROQ_GPU_PROFILE or COROQ_CARD_TIMES by default)",
                EVERY.as_millis()
            );
        }
        on
    })
}

fn wanted(asked: Option<&str>, measured: bool) -> bool {
    match asked.map(str::trim) {
        None | Some("") => measured,
        Some(value) => !matches!(value, "0" | "off" | "false"),
    }
}

#[derive(Clone, Copy)]
struct Reading {
    core: u64,
    most_core: u64,
    memory: u64,
    most_memory: u64,
    power: u64,
    temperature: u64,
}

fn read(adapter: &KernelAdapter) -> Option<Reading> {
    let mut node = NodePerformance { node: ENGINE_3D, ..Default::default() };
    if !adapter.query(NODE_PERFORMANCE, &mut node) || node.frequency == 0 {
        return None;
    }
    let mut card = AdapterPerformance::default();
    if !adapter.query(ADAPTER_PERFORMANCE, &mut card) {
        card = AdapterPerformance::default();
    }
    Some(Reading {
        core: node.frequency,
        most_core: node.most.max(node.most_overclocked),
        memory: card.memory,
        most_memory: card.most_memory,
        power: u64::from(card.power),
        temperature: u64::from(card.temperature),
    })
}

#[derive(Clone, Copy)]
struct Range {
    sum: u64,
    low: u64,
    high: u64,
}

impl Range {
    fn add(&mut self, first: bool, value: u64) {
        self.sum += value;
        self.low = if first { value } else { self.low.min(value) };
        self.high = self.high.max(value);
    }
}

struct Window {
    readings: u64,
    core: Range,
    memory: Range,
    power: Range,
    last: Reading,
}

impl Window {
    const fn new() -> Self {
        const NONE: Range = Range { sum: 0, low: 0, high: 0 };
        let last = Reading { core: 0, most_core: 0, memory: 0, most_memory: 0, power: 0, temperature: 0 };
        Self { readings: 0, core: NONE, memory: NONE, power: NONE, last }
    }

    fn add(&mut self, reading: Reading) {
        let first = self.readings == 0;
        self.readings += 1;
        self.core.add(first, reading.core);
        self.memory.add(first, reading.memory);
        self.power.add(first, reading.power);
        self.last = reading;
    }

    fn line(&self) -> Option<String> {
        if self.readings == 0 {
            return None;
        }
        let mhz = |hz: u64| hz as f64 / 1e6;
        let mean = |range: &Range| range.sum / self.readings;
        Some(format!(
            "3D engine {:.0} MHz on average, {:.0} to {:.0}, of {:.0}; memory {:.0} MHz on average, {:.0} to {:.0}, of {:.0}; \
             power {:.1} % of the card's limit on average, {:.1} % at most; {:.0} C",
            mhz(mean(&self.core)),
            mhz(self.core.low),
            mhz(self.core.high),
            mhz(self.last.most_core),
            mhz(mean(&self.memory)),
            mhz(self.memory.low),
            mhz(self.memory.high),
            mhz(self.last.most_memory),
            mean(&self.power) as f64 / 10.0,
            self.power.high as f64 / 10.0,
            self.last.temperature as f64 / 10.0,
        ))
    }
}

#[cfg(test)]
pub(super) fn now(luid: windows::Win32::Foundation::LUID) -> Option<String> {
    let mut window = Window::new();
    window.add(read(&KernelAdapter::open(luid.LowPart, luid.HighPart)?)?);
    window.line()
}

static WINDOW: Mutex<Window> = Mutex::new(Window::new());

fn start() {
    let Some(host) = crate::host::made() else { return };
    let luid = unsafe { host.device.GetAdapterLuid() };
    let Some(adapter) = KernelAdapter::open(luid.LowPart, luid.HighPart) else {
        tracing::warn!("the card's frequencies: not read, the card's adapter could not be opened");
        return;
    };
    let run = move || loop {
        if let Some(reading) = read(&adapter) {
            WINDOW.lock().unwrap_or_else(|e| e.into_inner()).add(reading);
        }
        std::thread::sleep(EVERY);
    };
    if let Err(error) = std::thread::Builder::new().name("coroq-card-mhz".to_owned()).spawn(run) {
        tracing::warn!(%error, "the card's frequencies: not read, no thread");
    }
}

pub(crate) fn report() {
    static STARTED: Once = Once::new();
    if !on() {
        return;
    }
    STARTED.call_once(start);
    let window = std::mem::replace(&mut *WINDOW.lock().unwrap_or_else(|e| e.into_inner()), Window::new());
    if let Some(line) = window.line() {
        tracing::info!("the card's frequencies (COROQ_CARD_MHZ), {} readings: {line}", window.readings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(core: u64, power: u64) -> Reading {
        Reading { core: core * 1_000_000, most_core: 3_090_000_000, memory: 15_001_000_000, most_memory: 15_001_000_000, power, temperature: 521 }
    }

    #[test]
    fn the_frequencies_are_read_with_a_measure_or_on_demand() {
        for (asked, measured, on) in [
            (None, false, false),
            (None, true, true),
            (Some(""), true, true),
            (Some("1"), false, true),
            (Some(" 0 "), true, false),
            (Some("off"), true, false),
        ] {
            assert_eq!(wanted(asked, measured), on, "{asked:?} {measured}");
        }
    }

    #[test]
    fn a_window_gives_the_mean_and_the_ends_of_its_readings() {
        let mut window = Window::new();
        assert_eq!(window.line(), None);
        for (core, power) in [(2_400, 500), (1_800, 300), (2_700, 700)] {
            window.add(at(core, power));
        }
        assert_eq!((window.core.low, window.core.high), (1_800_000_000, 2_700_000_000));
        let line = window.line().expect("three readings");
        assert!(line.starts_with("3D engine 2300 MHz on average, 1800 to 2700, of 3090; memory 15001 MHz on average"), "{line}");
        assert!(line.ends_with("power 50.0 % of the card's limit on average, 70.0 % at most; 52 C"), "{line}");
    }
}
