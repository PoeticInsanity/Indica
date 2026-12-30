// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_FRAME_STATISTICS_DISJOINT, DXGI_FRAME_STATISTICS, IDXGISwapChain3};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Picture {
    Generated,
    Middle,
    Title,
}

impl Picture {
    fn letter(self) -> &'static str {
        match self {
            Picture::Generated => "G",
            Picture::Middle => "M",
            Picture::Title => "K",
        }
    }
}

const SAMPLE: Duration = Duration::from_micros(250);
const LINE: Duration = Duration::from_secs(5);

const MOST: usize = 8192;

pub(super) struct Chain(pub(super) IDXGISwapChain3);
unsafe impl Send for Chain {}

#[derive(Clone, Copy, Default)]
pub(crate) struct Times {
    pub(crate) called: i64,
    pub(crate) asked: i64,
    pub(crate) way: u8,
    pub(crate) began: i64,
}

#[derive(Clone, Copy)]
struct Tagged {
    count: u32,
    picture: Picture,
    times: Times,
}

struct State {
    tagged: Mutex<VecDeque<Tagged>>,
    chain: Mutex<Option<Chain>>,
}

fn counter() -> i64 {
    let mut ticks = 0i64;
    unsafe { QueryPerformanceCounter(&mut ticks) };
    ticks
}

fn ticks_per_second() -> i64 {
    let mut hz = 0i64;
    unsafe { QueryPerformanceFrequency(&mut hz) };
    hz
}

fn in_ticks(time: Duration, hz: i64) -> i64 {
    (time.as_secs_f64() * hz as f64).round() as i64
}

fn row(count: u32, picture: Option<Picture>, shown: i64, Times { called, asked, way, began }: Times) -> String {
    format!("{count},{},{called},{shown},{asked},{way},{began}", picture.map_or("-", Picture::letter))
}

fn state() -> Option<&'static State> {
    static STATE: OnceLock<Option<&'static State>> = OnceLock::new();
    *STATE.get_or_init(|| {
        let value = std::env::var_os("COROQ_PRESENT_TIMES").filter(|v| !v.is_empty())?;
        let file = if value == "1" {
            None
        } else {
            let path = std::path::PathBuf::from(&value);
            match std::fs::File::create(&path) {
                Ok(file) => Some(file),
                Err(e) => {
                    tracing::warn!(path = %path.display(), error = %e, "present times: no file; the lines alone (COROQ_PRESENT_TIMES)");
                    None
                }
            }
        };
        let state: &'static State = Box::leak(Box::new(State { tagged: Mutex::new(VecDeque::new()), chain: Mutex::new(None) }));
        if let Err(e) = std::thread::Builder::new().name("coroq-present-times".into()).spawn(move || sampler(state, file)) {
            tracing::warn!(error = %e, "present times: no thread (COROQ_PRESENT_TIMES)");
            return None;
        }
        tracing::info!("present times: the screen's times of each present sampled every 250 µs, a line every 5 s (COROQ_PRESENT_TIMES)");
        Some(state)
    })
}

pub(crate) fn stamp() -> i64 {
    if state().is_some() { counter() } else { 0 }
}

pub(crate) fn detach() {
    if let Some(state) = state() {
        *state.chain.lock().unwrap_or_else(|e| e.into_inner()) = None;
        state.tagged.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

pub(crate) fn asked() -> bool {
    state().is_some()
}

pub(crate) fn presented(swap_chain: &IDXGISwapChain3, picture: Picture, called: i64) {
    presented_at(swap_chain, picture, Times { called, ..Times::default() });
}

pub(crate) fn presented_at(swap_chain: &IDXGISwapChain3, picture: Picture, times: Times) {
    let Some(state) = state() else { return };
    let Ok(count) = (unsafe { swap_chain.GetLastPresentCount() }) else { return };
    {
        let mut chain = state.chain.lock().unwrap_or_else(|e| e.into_inner());
        if chain.as_ref().is_none_or(|c| c.0 != *swap_chain) {
            *chain = Some(Chain(swap_chain.clone()));
        }
    }
    let mut tagged = state.tagged.lock().unwrap_or_else(|e| e.into_inner());
    if tagged.len() >= MOST {
        tagged.pop_front();
    }
    tagged.push_back(Tagged { count, picture, times });
}

pub(crate) fn began_at(step: Option<Instant>) -> i64 {
    let step = step.filter(|_| asked());
    step.map_or(0, |step| counter() - in_ticks(step.elapsed(), ticks_per_second()))
}

pub(crate) fn began(step: Option<Instant>) {
    let Some((state, step)) = state().zip(step) else { return };
    let began = began_at(Some(step));
    if let Some(last) = state.tagged.lock().unwrap_or_else(|e| e.into_inner()).back_mut() {
        last.times.began = began;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    count: u32,
    at: i64,
    picture: Option<Picture>,
}

#[derive(Debug, Default, PartialEq)]
struct Summary {
    to_title_ms: Option<f64>,
    to_generated_ms: Option<f64>,
    even_ms: Option<f64>,
    odd_ms: Option<f64>,
    under_4ms: f64,
    p99_ms: f64,
    shown: usize,
    missed: u64,
}

impl Summary {
    fn index(&self) -> Option<f64> {
        match (self.to_title_ms, self.to_generated_ms) {
            (Some(a), Some(b)) if b > 0.0 => Some(a / b),
            _ => None,
        }
    }

    fn alternation(&self) -> Option<f64> {
        match (self.even_ms, self.odd_ms) {
            (Some(a), Some(b)) if a.max(b) > 0.0 => Some(a.min(b) / a.max(b)),
            _ => None,
        }
    }
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

fn summarise(shown: &[Shown], first: u32, last: u32, hz: i64) -> Summary {
    let ms = |a: &Shown, b: &Shown| (b.at - a.at) as f64 * 1000.0 / hz as f64;
    let mut all = Vec::new();
    let (mut to_title, mut to_generated, mut even, mut odd) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, pair) in shown.windows(2).enumerate() {
        let gap = ms(&pair[0], &pair[1]);
        all.push(gap);
        if pair[1].count != pair[0].count + 1 {
            continue;
        }
        match (pair[0].picture, pair[1].picture) {
            (Some(Picture::Generated | Picture::Middle), Some(Picture::Title)) => to_title.push(gap),
            (Some(Picture::Title), Some(Picture::Generated | Picture::Middle)) => to_generated.push(gap),
            _ => {}
        }
        if i % 2 == 0 { even.push(gap) } else { odd.push(gap) }
    }
    let under = all.iter().filter(|g| **g < 4.0).count();
    let p99 = {
        let mut sorted = all.clone();
        sorted.sort_by(f64::total_cmp);
        sorted.get(((sorted.len() as f64 * 0.99).ceil() as usize).saturating_sub(1)).copied().unwrap_or(0.0)
    };
    let span = if last >= first { u64::from(last - first) + 1 } else { 0 };
    Summary {
        to_title_ms: median(to_title),
        to_generated_ms: median(to_generated),
        even_ms: median(even),
        odd_ms: median(odd),
        under_4ms: if all.is_empty() { 0.0 } else { under as f64 / all.len() as f64 },
        p99_ms: p99,
        shown: shown.len(),
        missed: span.saturating_sub(shown.len() as u64),
    }
}

fn sampler(state: &'static State, file: Option<std::fs::File>) {
    let mut out = file.map(|f| std::io::BufWriter::with_capacity(1 << 16, f));
    let hz = ticks_per_second();
    if let Some(out) = out.as_mut() {
        let _ = writeln!(out, "qpc_hz,{hz}");
        let _ = writeln!(out, "present_count,picture,called_qpc,shown_qpc,asked_qpc,way,began_qpc");
    }
    let mut screen: BTreeMap<u32, i64> = BTreeMap::new();
    let mut seen_last = None::<u32>;
    let mut per_refresh = 0i64;
    let mut last_sync: Option<(u32, i64)> = None;
    let mut next = None::<u32>;
    let (mut disjoint, mut refused) = (0u64, None::<String>);
    let mut line_at = Instant::now() + LINE;
    loop {
        std::thread::sleep(SAMPLE);
        let mut stats = DXGI_FRAME_STATISTICS::default();
        let result = state.chain.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|chain| {
            unsafe { chain.0.GetFrameStatistics(&mut stats) }
        });
        let Some(result) = result else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        match result {
            Ok(()) => {
                if let Some((refresh, at)) = last_sync
                    && stats.SyncRefreshCount > refresh
                {
                    per_refresh = (stats.SyncQPCTime - at) / i64::from(stats.SyncRefreshCount - refresh);
                }
                last_sync = Some((stats.SyncRefreshCount, stats.SyncQPCTime));
                if seen_last != Some(stats.PresentCount) && stats.PresentCount != 0 {
                    seen_last = Some(stats.PresentCount);
                    let late = i64::from(stats.SyncRefreshCount.saturating_sub(stats.PresentRefreshCount));
                    screen.insert(stats.PresentCount, stats.SyncQPCTime - late * per_refresh);
                }
            }
            Err(e) if e.code() == DXGI_ERROR_FRAME_STATISTICS_DISJOINT => disjoint += 1,
            Err(e) => {
                if refused.is_none() {
                    refused = Some(format!("{:#010x}", e.code().0 as u32));
                }
            }
        }
        if Instant::now() < line_at {
            continue;
        }
        line_at = Instant::now() + LINE;
        let tagged: Vec<Tagged> = state.tagged.lock().unwrap_or_else(|e| e.into_inner()).iter().copied().collect();
        let first = next.or_else(|| tagged.first().map(|t| t.count)).or_else(|| screen.keys().next().copied());
        let Some(first) = first else { continue };
        let tag = |count: u32| tagged.iter().find(|t| t.count == count);
        let from_screen = screen.range(first..).next().is_some();
        let (shown, last): (Vec<Shown>, u32) = if from_screen {
            let last = *screen.keys().next_back().unwrap_or(&first);
            let shown = screen.range(first..=last).map(|(&count, &at)| Shown { count, at, picture: tag(count).map(|t| t.picture) }).collect();
            (shown, last)
        } else {
            let shown: Vec<Shown> =
                tagged.iter().filter(|t| t.count >= first).map(|t| Shown { count: t.count, at: t.times.called, picture: Some(t.picture) }).collect();
            let last = shown.last().map_or(first, |s| s.count);
            (shown, last)
        };
        if shown.is_empty() {
            continue;
        }
        let s = summarise(&shown, first, last, hz);
        if let Some(out) = out.as_mut() {
            for one in &shown {
                let times = tag(one.count).map_or(Times::default(), |t| t.times);
                let _ = writeln!(out, "{}", row(one.count, one.picture, if from_screen { one.at } else { 0 }, times));
            }
            let _ = out.flush();
        }
        let source = if from_screen {
            "screen".to_owned()
        } else {
            format!("call times (statistics {})", refused.as_deref().map_or_else(|| format!("disjoint {disjoint}"), |r| format!("refused {r}")))
        };
        let shown_ms = |v: Option<f64>| v.map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"));
        tracing::info!(
            target: "coroq_gpu::present_times",
            source = %source,
            index = %s.index().map_or_else(|| "-".to_owned(), |v| format!("{v:.2}")),
            g_to_k_ms = %shown_ms(s.to_title_ms),
            k_to_g_ms = %shown_ms(s.to_generated_ms),
            alternation = %s.alternation().map_or_else(|| "-".to_owned(), |v| format!("{v:.2}")),
            under_4ms_pct = format_args!("{:.1}", s.under_4ms * 100.0),
            p99_ms = format_args!("{:.2}", s.p99_ms),
            shown = s.shown,
            missed = s.missed,
            "present times: gaps between pictures as shown over the last 5 s"
        );
        next = Some(last.wrapping_add(1));
        screen = screen.split_off(&next.unwrap_or(0));
        state.tagged.lock().unwrap_or_else(|e| e.into_inner()).retain(|t| t.count > last);
        disjoint = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_s_line_ends_with_the_start_of_its_step() {
        let times = Times { called: 900, asked: 800, way: 1, began: 400 };
        assert_eq!(row(7, Some(Picture::Title), 950, times), "7,K,900,950,800,1,400");
        assert_eq!(row(8, Some(Picture::Generated), 0, Times { called: 910, ..Times::default() }), "8,G,910,0,0,0,0");
        assert_eq!(row(9, None, 970, Times::default()), "9,-,0,970,0,0,0");
        assert_eq!(in_ticks(Duration::from_micros(1_500), 10_000_000), 15_000);
    }
}
