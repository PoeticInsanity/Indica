// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port of first-bind hitch timing (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

pub(crate) mod lately;
pub(crate) mod long_calls;
mod paging;

use std::fmt::Write as _;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::submit_zones::{StageTotals, stage_totals};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Activity {
    TitleExecutes = 0,
    FirstDrawMakings,
    PipelineWaits,
    WorkerMakings,
    HostCompiles,
    BlobLoads,
    ShaderTranslations,
    TranslationWaits,
    TitleKernelCreations,
    LayerKernelCreations,
    MipEvacuations,
    VramTrimPasses,
    VramTrimLetGo,
    ResidencyPriorities,
    BudgetChanges,
    DlssFeatures,
    FrameGenerationFeatures,
    DriverCacheLooks,
    DriverCacheViewChecks,
    RetiresInPlace,
    RetiresApart,
    StorageReads,
    AudioLateFills,
    Presents,
    RoomWaits,
    GraphicsTurnWaits,
    SlowCardCalls,
    LineWaits,
    DropsInPlace,
    DropsApart,
    ListGiveUps,
    FenceWaits,
    HeapPasses,
    HeapHelperWaits,
    HeapPassWaits,
    NewLevels,
    WrittenSlots,
    HeldSlots,
    EndedSlots,
    LongSlotLists,
    FirstBindLocks,
    FirstBinds,
    SlotWaits,
}

const ACTIVITIES: usize = 43;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Amount {
    Nothing,
    Bytes,
    Of(&'static str),
}

impl Activity {
    const ALL: [Activity; ACTIVITIES] = [
        Activity::TitleExecutes,
        Activity::LineWaits,
        Activity::SlowCardCalls,
        Activity::GraphicsTurnWaits,
        Activity::Presents,
        Activity::RoomWaits,
        Activity::FenceWaits,
        Activity::SlotWaits,
        Activity::HeapPassWaits,
        Activity::HeapPasses,
        Activity::HeapHelperWaits,
        Activity::NewLevels,
        Activity::WrittenSlots,
        Activity::HeldSlots,
        Activity::EndedSlots,
        Activity::LongSlotLists,
        Activity::FirstDrawMakings,
        Activity::FirstBindLocks,
        Activity::FirstBinds,
        Activity::PipelineWaits,
        Activity::WorkerMakings,
        Activity::HostCompiles,
        Activity::BlobLoads,
        Activity::ShaderTranslations,
        Activity::TranslationWaits,
        Activity::TitleKernelCreations,
        Activity::LayerKernelCreations,
        Activity::MipEvacuations,
        Activity::VramTrimPasses,
        Activity::VramTrimLetGo,
        Activity::ResidencyPriorities,
        Activity::BudgetChanges,
        Activity::DlssFeatures,
        Activity::FrameGenerationFeatures,
        Activity::DriverCacheLooks,
        Activity::DriverCacheViewChecks,
        Activity::RetiresInPlace,
        Activity::RetiresApart,
        Activity::ListGiveUps,
        Activity::DropsInPlace,
        Activity::DropsApart,
        Activity::StorageReads,
        Activity::AudioLateFills,
    ];

    fn label(self) -> &'static str {
        match self {
            Activity::TitleExecutes => "the title's execute calls",
            Activity::FirstBindLocks => "waits of 10 us or more for a first pipeline bind lock",
            Activity::FirstBinds => "pipeline binds of 10 us or more under the first bind lock",
            Activity::FirstDrawMakings => "pipelines made by title threads at their first draw",
            Activity::PipelineWaits => "title threads' waits for pipelines they did not make",
            Activity::WorkerMakings => "pipelines made by the workers",
            Activity::HostCompiles => "host pipelines compiled by the driver",
            Activity::BlobLoads => "host pipelines made from their blobs",
            Activity::ShaderTranslations => "shader translations",
            Activity::TranslationWaits => "waits for another thread's shader translation",
            Activity::TitleKernelCreations => "kernel creations of memory on title threads",
            Activity::LayerKernelCreations => "kernel creations of memory on the layer's threads",
            Activity::MipEvacuations => "mip evacuation passes",
            Activity::VramTrimPasses => "vram trim passes",
            Activity::VramTrimLetGo => "objects the vram trim let go",
            Activity::ResidencyPriorities => "residency priority calls",
            Activity::BudgetChanges => "the system's words of a budget change",
            Activity::DlssFeatures => "DLSS features made",
            Activity::FrameGenerationFeatures => "frame generation features made",
            Activity::DriverCacheLooks => "driver shader cache looks",
            Activity::DriverCacheViewChecks => "driver cache view checks",
            Activity::RetiresInPlace => "list retires in place",
            Activity::RetiresApart => "list retires on their own thread",
            Activity::StorageReads => "storage reads",
            Activity::AudioLateFills => "audio late fills",
            Activity::Presents => "swap chain presents",
            Activity::RoomWaits => "waits for the card to finish one of the images before a present",
            Activity::GraphicsTurnWaits => "waits for the graphics queue's turn",
            Activity::SlowCardCalls => "calls of 2 ms or more on the card-calls thread",
            Activity::LineWaits => "waits for the card-calls thread",
            Activity::DropsInPlace => "objects let go after their submissions where they landed",
            Activity::DropsApart => "objects let go after their submissions on their own thread",
            Activity::ListGiveUps => "title lists given up by the list fence",
            Activity::FenceWaits => "the title's waits for a fence value without an event",
            Activity::HeapPasses => "heap passes",
            Activity::HeapHelperWaits => "a heap pass's waits for its helpers",
            Activity::HeapPassWaits => "submissions' waits for the heap pass",
            Activity::NewLevels => "sends of new texture levels",
            Activity::WrittenSlots => "passes over the texture slots the title wrote",
            Activity::HeldSlots => "passes over held texture slots",
            Activity::EndedSlots => "passes over slots of textures let go",
            Activity::LongSlotLists => "walks through the many slots of one texture",
            Activity::SlotWaits => "draws' waits for the card to give descriptor slots back",
        }
    }

    fn amount(self) -> Amount {
        match self {
            Activity::MipEvacuations | Activity::VramTrimLetGo | Activity::StorageReads => Amount::Bytes,
            Activity::ResidencyPriorities | Activity::DropsInPlace | Activity::DropsApart => Amount::Of("objects"),
            Activity::AudioLateFills => Amount::Of("periods missed"),
            Activity::HeapPasses
            | Activity::WrittenSlots
            | Activity::HeldSlots
            | Activity::EndedSlots
            | Activity::LongSlotLists => Amount::Of("slots"),
            Activity::NewLevels => Amount::Of("textures"),
            _ => Amount::Nothing,
        }
    }
}

#[repr(align(64))]
struct Slot {
    events: AtomicU64,
    micros: AtomicU64,
    longest: AtomicU64,
    amount: AtomicU64,
}

static SLOTS: [Slot; ACTIVITIES] = [const {
    Slot {
        events: AtomicU64::new(0),
        micros: AtomicU64::new(0),
        longest: AtomicU64::new(0),
        amount: AtomicU64::new(0),
    }
}; ACTIVITIES];

#[inline]
fn slot(kind: Activity) -> &'static Slot {
    &SLOTS[kind as usize]
}

#[inline]
pub fn once(kind: Activity) {
    slot(kind).events.fetch_add(1, Relaxed);
}

#[inline]
pub fn note(kind: Activity, amount: u64) {
    note_many(kind, 1, amount);
}

#[inline]
pub fn note_many(kind: Activity, events: u64, amount: u64) {
    if events == 0 {
        return;
    }
    lately::note(kind, 0);
    let s = slot(kind);
    if amount != 0 {
        s.amount.fetch_add(amount, Relaxed);
    }
    s.events.fetch_add(events, Relaxed);
}

#[inline]
pub fn note_us(kind: Activity, micros: u64) {
    note_timed(kind, micros, 0);
}

#[inline]
pub fn note_timed(kind: Activity, micros: u64, amount: u64) {
    lately::note(kind, micros);
    long_calls::of(kind, micros);
    let s = slot(kind);
    s.micros.fetch_add(micros, Relaxed);
    s.longest.fetch_max(micros, Relaxed);
    if amount != 0 {
        s.amount.fetch_add(amount, Relaxed);
    }
    s.events.fetch_add(1, Relaxed);
}

#[cfg(test)]
pub(crate) fn counted(kind: Activity) -> [u64; 3] {
    let s = slot(kind);
    [&s.events, &s.micros, &s.amount].map(|n| n.load(Relaxed))
}

pub struct Timed(Activity, Instant);

pub fn timed(kind: Activity) -> Timed {
    Timed(kind, Instant::now())
}

impl Drop for Timed {
    fn drop(&mut self) {
        note_us(self.0, self.1.elapsed().as_micros().min(u128::from(u64::MAX)) as u64);
    }
}

pub(crate) const HOST_FIGURES: usize = 6;

const WINDOW: usize = 120;
const MEDIAN_EVERY: u32 = 30;
const LEAST_SAMPLES: usize = 30;
const IN_PLAY_US: u32 = 100_000;
const LEAST_US: u32 = 25_000;
const OVER_MEDIAN_US: u32 = 8_000;
const LINES_A_SECOND: u32 = 4;
const LINES_A_SESSION: u32 = 600;
const SUMMARY_EVERY: Duration = Duration::from_secs(60);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var_os("COROQ_HITCH_LOG").as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame spikes: a line for each time between two of the title's presents past twice the median and 8 ms \
             over it (25 ms or more, in play), with what the layer counted meanwhile; at most {LINES_A_SECOND} a \
             second and {LINES_A_SESSION} a session, the rest counted once a minute (COROQ_HITCH_LOG: on unless 0)"
        );
        on
    })
}

fn wanted(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_none_or(|v| v != "0")
}

fn is_spike(interval_us: u32, median_us: u32) -> bool {
    median_us < IN_PLAY_US
        && interval_us >= LEAST_US
        && interval_us > median_us.saturating_mul(2).max(median_us + OVER_MEDIAN_US)
}

struct Median {
    ring: [u32; WINDOW],
    len: usize,
    next: usize,
    since: u32,
    value: Option<u32>,
}

impl Median {
    const fn new() -> Median {
        Median { ring: [0; WINDOW], len: 0, next: 0, since: 0, value: None }
    }

    fn push(&mut self, us: u32) {
        self.ring[self.next] = us;
        self.next = (self.next + 1) % WINDOW;
        self.len = (self.len + 1).min(WINDOW);
        self.since += 1;
        if self.len >= LEAST_SAMPLES && (self.value.is_none() || self.since >= MEDIAN_EVERY) {
            let mut sorted = self.ring;
            let window = &mut sorted[..self.len];
            let middle = window.len() / 2;
            self.value = Some(*window.select_nth_unstable(middle).1);
            self.since = 0;
        }
    }
}

#[derive(Default)]
struct Limit {
    second: Option<Instant>,
    in_second: u32,
    said: u32,
}

impl Limit {
    fn allow(&mut self, now: Instant) -> bool {
        if self.second.is_none_or(|at| now.saturating_duration_since(at) >= Duration::from_secs(1)) {
            self.second = Some(now);
            self.in_second = 0;
        }
        if self.in_second >= LINES_A_SECOND || self.said >= LINES_A_SESSION {
            return false;
        }
        self.in_second += 1;
        self.said += 1;
        true
    }
}

#[derive(Default)]
struct Minute {
    since: Option<Instant>,
    spikes: u32,
    said: u32,
    longest_us: u32,
}

#[derive(Clone, Copy, Default)]
struct Delta {
    events: u64,
    micros: u64,
    longest: u64,
    amount: u64,
}

pub(crate) struct Spikes {
    median: Median,
    events: [u64; ACTIVITIES],
    micros: [u64; ACTIVITIES],
    amount: [u64; ACTIVITIES],
    host: [u64; HOST_FIGURES],
    stages: Option<StageTotals>,
    paging: Option<paging::Paging>,
    limit: Limit,
    minute: Minute,
}

impl Spikes {
    pub(crate) fn new() -> Spikes {
        Spikes {
            median: Median::new(),
            events: [0; ACTIVITIES],
            micros: [0; ACTIVITIES],
            amount: [0; ACTIVITIES],
            host: [0; HOST_FIGURES],
            stages: None,
            paging: None,
            limit: Limit::default(),
            minute: Minute::default(),
        }
    }

    pub(crate) fn frame(&mut self, interval_us: Option<u32>, now: Instant, host: [u64; HOST_FIGURES]) {
        if !on() {
            return;
        }
        let mut deltas = [Delta::default(); ACTIVITIES];
        for (i, s) in SLOTS.iter().enumerate() {
            let events = s.events.load(Relaxed);
            if events == self.events[i] {
                continue;
            }
            let [micros, amount] = [&s.micros, &s.amount].map(|c| c.load(Relaxed));
            deltas[i] = Delta {
                events: events.wrapping_sub(self.events[i]),
                micros: micros.wrapping_sub(self.micros[i]),
                longest: s.longest.swap(0, Relaxed),
                amount: amount.wrapping_sub(self.amount[i]),
            };
            (self.events[i], self.micros[i], self.amount[i]) = (events, micros, amount);
        }
        let host_deltas: [u64; HOST_FIGURES] = std::array::from_fn(|i| host[i].saturating_sub(self.host[i]));
        self.host = host;
        let stages = stage_totals();
        let stages_before = std::mem::replace(&mut self.stages, stages);
        let paging = paging::Paging::now();
        let paging_before = std::mem::replace(&mut self.paging, paging);
        let minute_since = *self.minute.since.get_or_insert(now);
        if let Some(us) = interval_us {
            crate::memory::heaps::tried::image(now, us);
            let median = self.median.value;
            self.median.push(us);
            if let Some(median) = median
                && is_spike(us, median)
            {
                self.minute.spikes += 1;
                self.minute.longest_us = self.minute.longest_us.max(us);
                if self.limit.allow(now) {
                    self.minute.said += 1;
                    let stages = stages.zip(stages_before).map(|(now, before)| now.since(&before));
                    let mut text =
                        spike_line(us, median, crate::submission::frame::current(), &deltas, &host_deltas, stages);
                    if let Some((now, before)) = paging.zip(paging_before) {
                        let _ = write!(text, "; {}", now.since(&before));
                    }
                    tracing::info!(target: "coroq_gpu::host", "{text}");
                }
            }
        }
        let over = now.saturating_duration_since(minute_since);
        if over >= SUMMARY_EVERY {
            let m = std::mem::take(&mut self.minute);
            self.minute.since = Some(now);
            if m.spikes > 0 {
                tracing::info!(
                    target: "coroq_gpu::host",
                    "frame spikes over the last {} s: {} past twice the median (and 8 ms over it, 25 ms or more), {} \
                     said, {} only counted (at most {LINES_A_SECOND} lines a second, {LINES_A_SESSION} a session; {} \
                     said so far), the longest {:.1} ms (COROQ_HITCH_LOG)",
                    over.as_secs(),
                    m.spikes,
                    m.said,
                    m.spikes - m.said,
                    self.limit.said,
                    f64::from(m.longest_us) / 1e3,
                );
            }
        }
    }

    pub(crate) fn taken(&mut self) {
        self.host = [0; HOST_FIGURES];
    }
}

fn spike_line(
    interval_us: u32,
    median_us: u32,
    frame: u64,
    deltas: &[Delta; ACTIVITIES],
    host: &[u64; HOST_FIGURES],
    stages: Option<String>,
) -> String {
    let ms = |us: u64| us as f64 / 1e3;
    let mut text = format!(
        "frame spike: {:.1} ms between two of the title's presents (median {:.1} ms, frame {frame}); meanwhile: ",
        f64::from(interval_us) / 1e3,
        f64::from(median_us) / 1e3,
    );
    let mut parts = 0;
    for kind in Activity::ALL {
        let d = deltas[kind as usize];
        if d.events == 0 {
            continue;
        }
        if parts > 0 {
            text.push_str(", ");
        }
        parts += 1;
        let _ = write!(text, "{} {}", kind.label(), d.events);
        match kind.amount() {
            Amount::Bytes if d.amount > 0 => {
                let _ = write!(text, " ({:.1} MB)", d.amount as f64 / 1e6);
            }
            Amount::Of(word) if d.amount > 0 => {
                let _ = write!(text, " ({} {word})", d.amount);
            }
            _ => {}
        }
        if d.micros > 0 {
            let _ = write!(text, " in {:.1} ms (longest {:.1} ms)", ms(d.micros), ms(d.longest));
        }
    }
    if parts == 0 {
        text.push_str("nothing the layer counts");
    }
    let [copies_us, copies_bytes, preparing_us, card_us, back_us, back_bytes] = *host;
    let mut submitting = Vec::new();
    if preparing_us > 0 {
        submitting.push(format!("preparing {:.1} ms", ms(preparing_us)));
    }
    if card_us > 0 {
        submitting.push(format!("waiting for the card {:.1} ms", ms(card_us)));
    }
    if copies_us + copies_bytes > 0 {
        submitting.push(format!("copies {:.1} ms {:.1} MB", ms(copies_us), copies_bytes as f64 / 1e6));
    }
    if back_us + back_bytes > 0 {
        submitting.push(format!("copying back {:.1} ms {:.1} MB", ms(back_us), back_bytes as f64 / 1e6));
    }
    if !submitting.is_empty() {
        let _ = write!(text, "; submissions: {}", submitting.join(", "));
    }
    if let Some(stages) = stages {
        let _ = write!(text, "; the submissions' stages: {stages}");
    }
    let [_, _, making_now, waiting] = crate::pipeline::host_counts();
    let _ = write!(text, "; at this present, pipelines waiting to be made {waiting}, being made now {making_now}");
    if crate::memory::card_budget::trim::on() {
        let _ = write!(text, "; vram trim tier {}", crate::memory::card_budget::trim::tier().name());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spike_is_twice_the_median_and_eight_ms_over_it_and_at_least_25_ms_in_play() {
        assert!(is_spike(40_000, 16_000));
        assert!(!is_spike(30_000, 16_000));
        assert!(!is_spike(24_000, 8_000));
        assert!(is_spike(26_000, 8_000));
        assert!(!is_spike(60_000, 33_000));
        assert!(is_spike(67_000, 33_000));
        assert!(!is_spike(300_000, 120_000));
        assert!(is_spike(2_522_900, 27_700));
        assert!(is_spike(u32::MAX, 16_000));
        assert!(!is_spike(2_522_900, 120_000));
    }

    #[test]
    fn the_median_waits_for_its_samples_then_follows_the_window() {
        let mut m = Median::new();
        for _ in 0..LEAST_SAMPLES - 1 {
            m.push(16_000);
        }
        assert_eq!(m.value, None);
        m.push(16_000);
        assert_eq!(m.value, Some(16_000));
        for _ in 0..WINDOW {
            m.push(33_000);
        }
        assert_eq!(m.value, Some(33_000));
        m.push(500_000);
        assert_eq!(m.value, Some(33_000));
    }

    #[test]
    fn lines_are_held_to_four_a_second_and_six_hundred_a_session() {
        let mut limit = Limit::default();
        let start = Instant::now();
        let allowed = (0..10).filter(|_| limit.allow(start)).count();
        assert_eq!(allowed, 4);
        assert!(limit.allow(start + Duration::from_millis(1001)));
        let mut said = limit.said;
        let mut at = start + Duration::from_secs(2);
        while said < LINES_A_SESSION {
            if limit.allow(at) {
                said += 1;
            }
            at += Duration::from_secs(1);
        }
        assert!(!limit.allow(at + Duration::from_secs(5)));
        assert_eq!(limit.said, LINES_A_SESSION);
    }

    #[test]
    fn every_activity_is_said_once() {
        let mut seen = [false; ACTIVITIES];
        for kind in Activity::ALL {
            assert!(!seen[kind as usize]);
            seen[kind as usize] = true;
        }
        assert!(seen.iter().all(|&s| s));
    }

    #[test]
    fn the_switch_is_on_unless_zero() {
        assert!(wanted(None));
        assert!(wanted(Some(std::ffi::OsStr::new("1"))));
        assert!(!wanted(Some(std::ffi::OsStr::new("0"))));
    }

    #[test]
    fn a_spike_line_names_only_what_happened() {
        let mut deltas = [Delta::default(); ACTIVITIES];
        deltas[Activity::TitleExecutes as usize] = Delta { events: 3, micros: 81_200, longest: 79_600, amount: 0 };
        deltas[Activity::MipEvacuations as usize] = Delta { events: 1, micros: 0, longest: 0, amount: 16_000_000 };
        deltas[Activity::AudioLateFills as usize] = Delta { events: 1, micros: 0, longest: 0, amount: 2 };
        deltas[Activity::HeapPassWaits as usize] = Delta { events: 1, micros: 7_300, longest: 7_300, amount: 0 };
        deltas[Activity::HeapPasses as usize] = Delta { events: 1, micros: 9_200, longest: 9_200, amount: 4_705 };
        deltas[Activity::NewLevels as usize] = Delta { events: 2, micros: 8_000, longest: 7_000, amount: 1_416 };
        let host = [0, 0, 3_100, 0, 0, 0];
        let text = spike_line(87_400, 24_100, 18_233, &deltas, &host, None);
        assert!(text.starts_with(
            "frame spike: 87.4 ms between two of the title's presents (median 24.1 ms, frame 18233); meanwhile: \
             the title's execute calls 3 in 81.2 ms (longest 79.6 ms), submissions' waits for the heap pass 1 in \
             7.3 ms (longest 7.3 ms), heap passes 1 (4705 slots) in 9.2 ms (longest 9.2 ms), sends of new texture \
             levels 2 (1416 textures) in 8.0 ms (longest 7.0 ms), mip evacuation passes 1 (16.0 MB), audio late fills 1 (2 periods missed); submissions: preparing 3.1 ms; at this present, \
             pipelines waiting to be made"
        ));
        let text = spike_line(87_400, 24_100, 18_233, &deltas, &host, Some("submit: sweep 9.0 ms".to_owned()));
        assert!(text.contains("preparing 3.1 ms; the submissions' stages: submit: sweep 9.0 ms; at this present"));
    }
}
