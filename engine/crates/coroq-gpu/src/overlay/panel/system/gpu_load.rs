use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE};

use super::Sample;
use crate::platform::KernelAdapter;
use crate::platform::card_state::CardState;
use pdh::Query;

mod pdh;

static ENABLED: LazyLock<bool> =
    LazyLock::new(|| requested(std::env::var("COROQ_GPU_LOAD_WINDOWS").ok().as_deref()));

fn requested(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

#[derive(Default)]
pub(super) struct Meter {
    adapter: Option<LUID>,
    opened: OnceCell<Option<KernelAdapter>>,
    query: Option<Query>,
    retry: Option<Instant>,
    primed: bool,
}

impl Meter {
    pub(super) fn new(desc: &DXGI_ADAPTER_DESC1) -> Self {
        let hardware = desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0;
        Self {
            adapter: (hardware && *ENABLED).then_some(desc.AdapterLuid),
            ..Self::default()
        }
    }

    pub(super) fn pause(&mut self) {
        self.primed = false;
    }

    pub(super) fn sample(&mut self, s: &mut Sample) {
        let primed = std::mem::take(&mut self.primed);
        fill(s, self.adapter, |adapter| self.windows(adapter, primed));
        if s.gpu_temp.is_none()
            && let Some(card) = self.card()
        {
            fill_state(s, CardState::read(card));
        }
    }

    fn card(&self) -> Option<&KernelAdapter> {
        let adapter = self.adapter?;
        self.opened.get_or_init(|| KernelAdapter::open(adapter.LowPart, adapter.HighPart)).as_ref()
    }

    fn windows(&mut self, adapter: LUID, primed: bool) -> Option<u32> {
        if self.retry.is_some_and(|at| Instant::now() < at) {
            return None;
        }
        if self.query.is_none() {
            self.query = Query::open(c"\\GPU Engine(*)\\Utilization Percentage");
        }
        let Some(query) = self.query.as_mut().filter(|q| q.collect()) else {
            self.query = None;
            self.retry = (!primed).then(|| Instant::now() + Duration::from_secs(5));
            return None;
        };
        self.retry = None;
        self.primed = true;
        if !primed {
            return None;
        }
        busiest(adapter, query.readings()?)
    }
}

fn fill(s: &mut Sample, adapter: Option<LUID>, windows: impl FnOnce(LUID) -> Option<u32>) {
    s.gpu_busy = s.gpu_busy.or_else(|| adapter.and_then(windows));
}

fn fill_state(s: &mut Sample, card: CardState) {
    let whole = |value: u64, unit: u64, most: u64| {
        let value = (value + unit / 2) / unit;
        (1..=most).contains(&value).then_some(value as u32)
    };
    s.gpu_temp = s.gpu_temp.or_else(|| whole(card.temperature, 10, 150));
    s.gpu_clock = s.gpu_clock.or_else(|| whole(card.core, 1_000_000, 9_999));
}

fn busiest<'a>(adapter: LUID, readings: impl Iterator<Item = (&'a str, f64)>) -> Option<u32> {
    let mut totals = HashMap::new();
    for (name, percent) in readings {
        if percent.is_finite()
            && percent >= 0.0
            && let Some(key) = engine(name, adapter)
        {
            *totals.entry(key).or_insert(0.0) += percent;
        }
    }
    totals
        .into_values()
        .reduce(f64::max)
        .map(|p| p.min(100.0).round() as u32)
}

fn engine(name: &str, adapter: LUID) -> Option<(u32, u32)> {
    let (pid, rest) = name.strip_prefix("pid_")?.split_once("_luid_")?;
    pid.parse::<u32>().ok()?;
    let (high, rest) = rest.split_once('_')?;
    let (low, rest) = rest.split_once("_phys_")?;
    let hex = |part: &str| u32::from_str_radix(part.strip_prefix("0x")?, 16).ok();
    if hex(high)? != adapter.HighPart as u32 || hex(low)? != adapter.LowPart {
        return None;
    }
    let (physical, rest) = rest.split_once("_eng_")?;
    let (index, _) = rest.split_once("_engtype_")?;
    Some((physical.parse().ok()?, index.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_gives_the_temperature_and_the_clock_of_a_card_whose_maker_gives_none() {
        let radeon = CardState { core: 2_409_600_000, temperature: 614, power: 820, ..CardState::default() };
        let mut s = Sample::default();
        fill_state(&mut s, radeon);
        assert_eq!((s.gpu_temp, s.gpu_clock, s.gpu_power), (Some(61), Some(2410), None));
        let mut s = Sample { gpu_temp: Some(64), gpu_clock: Some(2760), ..Sample::default() };
        fill_state(&mut s, radeon);
        assert_eq!((s.gpu_temp, s.gpu_clock), (Some(64), Some(2760)), "what NVIDIA's library said stays");
        for silent in [CardState::default(), CardState { core: 90_000_000_000, temperature: 40_000, ..CardState::default() }] {
            let mut s = Sample::default();
            fill_state(&mut s, silent);
            assert_eq!((s.gpu_temp, s.gpu_clock), (None, None), "{silent:?}");
        }
    }

    #[test]
    fn no_card_is_opened_for_software_or_with_the_switch_off() {
        let mut meter = Meter::default();
        assert!(meter.card().is_none());
        let mut s = Sample::default();
        meter.sample(&mut s);
        assert_eq!((s.gpu_busy, s.gpu_temp, s.gpu_clock), (None, None, None));
    }
}
