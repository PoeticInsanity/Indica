// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, ID3D12Device, ID3D12Heap,
};

use super::Counts;
use crate::host::background_threads;

pub(crate) mod tables;
#[cfg(test)]
pub(crate) mod tests;
mod window;

const SWITCH: &str = "COROQ_HEAP_BY_DRIVER";

const HEAP: u64 = (196 << 20) + crate::memory::shadow::BELOW;

const UNUSED_MOST: u64 = 8 << 20;

const SPARED: u64 = 8 << 20;

const TRIES: usize = 3;

const REPORTS_APART: u32 = 30;

const SMALL_BAR: [u64; 2] = [224 << 20, 192 << 20];

static WINDOWED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Ordinary,
    Window,
}

impl Way {
    fn word(self) -> &'static str {
        match self {
            Way::Ordinary => "ordinary",
            Way::Window => "window",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Way::Ordinary => "an ordinary heap",
            Way::Window => "a heap in the card's window",
        }
    }
}

fn ways(asked: Option<&str>, no_large_bar: bool) -> &'static [Way] {
    match asked.map(str::trim) {
        Some("1") if no_large_bar => &[Way::Window],
        Some("1") => &[Way::Ordinary, Way::Window],
        Some("ordinary") => &[Way::Ordinary],
        Some("window") => &[Way::Window],
        _ => &[],
    }
}

trait Driver {
    fn counted(&self) -> Option<[u64; 2]>;
    fn window(&self) -> Result<[u64; 2], String>;
    fn make(&self, way: Way, desc: &D3D12_HEAP_DESC) -> Result<ID3D12Heap, String>;
}

fn asked_ways() -> &'static [Way] {
    ways(std::env::var(SWITCH).ok().as_deref(), super::small_bar())
}

struct Real<'a> {
    device: &'a ID3D12Device,
    counts: &'static Counts,
}

impl Driver for Real<'_> {
    fn counted(&self) -> Option<[u64; 2]> {
        self.counts.now()
    }

    fn window(&self) -> Result<[u64; 2], String> {
        let room = window::calls(&self.counts.adapter)?.room(self.device)?;
        let [total, free] = SMALL_BAR;
        let taken = WINDOWED.load(Ordering::Relaxed);
        Ok(if super::small_bar() { [total, free.saturating_sub(taken)] } else { room })
    }

    fn make(&self, way: Way, desc: &D3D12_HEAP_DESC) -> Result<ID3D12Heap, String> {
        if way == Way::Window {
            let heap = window::calls(&self.counts.adapter)?.heap(self.device, desc)?;
            WINDOWED.fetch_add(desc.SizeInBytes, Ordering::Relaxed);
            return Ok(heap);
        }
        let mut heap: Option<ID3D12Heap> = None;
        unsafe { self.device.CreateHeap(desc, &mut heap) }.map_err(|error| error.to_string())?;
        heap.ok_or_else(|| "no heap came back".to_owned())
    }
}

fn driver_of(device: &ID3D12Device) -> Option<Box<dyn Driver + '_>> {
    #[cfg(test)]
    if let Some(stand) = tests::stand_in(device) {
        return Some(stand);
    }
    static COUNTS: OnceLock<Option<Counts>> = OnceLock::new();
    let counts = COUNTS.get_or_init(|| Counts::of(device)).as_ref()?;
    Some(Box::new(Real { device, counts }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Went {
    OnTheCard,
    InThePc,
    Unclear,
}

fn went(bytes: u64, before: [u64; 2], after: [u64; 2]) -> Went {
    let [card, pc] = [0, 1].map(|at| after[at].saturating_sub(before[at]));
    match (card >= bytes / 4 * 3, pc >= bytes / 4) {
        (true, false) => Went::OnTheCard,
        (false, true) => Went::InThePc,
        _ => Went::Unclear,
    }
}

fn on_the_card(driver: &dyn Driver, way: Way, bytes: u64) -> Result<ID3D12Heap, String> {
    if way == Way::Window {
        let [total, free] = driver.window()?;
        if free < bytes + SPARED {
            let [total, free, needed] = [total, free, bytes + SPARED + (1 << 20) - 1].map(|bytes| bytes >> 20);
            return Err(format!(
                "the processor sees {total} MB of the card, {free} of them free, and it needs {needed}"
            ));
        }
    }
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: bytes,
        Properties: super::written_by_the_cpu(),
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    for _ in 0..TRIES {
        let counted = || driver.counted().ok_or("Windows does not count the memory of this card");
        let before = counted()?;
        let heap = driver.make(way, &desc)?;
        match went(bytes, before, counted()?) {
            Went::OnTheCard => return Ok(heap),
            Went::InThePc => return Err("the driver puts it in the PC's memory".to_owned()),
            Went::Unclear => {}
        }
    }
    Err(format!("{TRIES} were made and Windows never said clearly where they are"))
}

struct Settled {
    way: Option<Way>,
    why: String,
}

struct Kept {
    heap: ID3D12Heap,
    bytes: u64,
}

static SETTLED: OnceLock<Settled> = OnceLock::new();
static REPORTS: AtomicU32 = AtomicU32::new(0);
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn kept() -> MutexGuard<'static, Option<Kept>> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

fn seen_by_the_processor(driver: &dyn Driver) -> String {
    match driver.window() {
        Ok([total, free]) => format!("the processor sees {} MB of the card, {} of them free", total >> 20, free >> 20),
        Err(why) => format!("{}: {why}", Way::Window.name()),
    }
}

fn driver_to_ask(device: &ID3D12Device) -> Result<Box<dyn Driver + '_>, String> {
    if super::uma(device) != Some(false) {
        return Err("this card has no memory of its own".to_owned());
    }
    if background_threads::preparing() {
        return Err("nothing is drawn here".to_owned());
    }
    driver_of(device).ok_or_else(|| "Windows does not find this card".to_owned())
}

fn settle(device: &ID3D12Device) -> Settled {
    let copies = |why: String| Settled { way: None, why };
    let driver = match driver_to_ask(device) {
        Ok(driver) => driver,
        Err(why) => return copies(why),
    };
    let ways = asked_ways();
    if ways.is_empty() {
        return copies(format!("{SWITCH} is off; {}", seen_by_the_processor(&*driver)));
    }
    let mut refused = Vec::new();
    for &way in ways {
        if way == Way::Window && driver.window().is_ok() {
            tables::settled(device, true);
        }
        let started = Instant::now();
        let made = on_the_card(&*driver, way, HEAP);
        let ms = started.elapsed().as_secs_f64() * 1e3;
        match made {
            Ok(heap) => {
                *kept() = Some(Kept { heap, bytes: HEAP });
                let place = format!("{}, {} MB in {ms:.1} ms", way.name(), HEAP >> 20);
                let more = (way == Way::Window).then(|| seen_by_the_processor(&*driver));
                let why = [place].into_iter().chain(more).chain(refused).collect::<Vec<_>>().join("; ");
                return Settled { way: Some(way), why };
            }
            Err(why) => refused.push(format!("{}: {why} ({ms:.1} ms)", way.name())),
        }
    }
    copies(refused.join("; "))
}

fn way() -> Option<Way> {
    SETTLED.get()?.way
}

pub(crate) fn chosen() -> bool {
    way().is_some()
}

pub(super) fn settled(device: &ID3D12Device) -> bool {
    SETTLED.get_or_init(|| settle(device)).way.is_some()
}

pub(super) fn told() -> (&'static str, String) {
    match SETTLED.get() {
        Some(Settled { way: Some(way), why }) => (way.word(), format!("the processor writes it on the card, in {why}")),
        Some(Settled { way: None, why }) => ("copies", format!("the copy queue sends it to the card: {why}")),
        None => ("copies", "the copy queue sends it to the card, as asked".to_owned()),
    }
}

pub(crate) fn heap(device: &ID3D12Device, bytes: u64) -> Option<ID3D12Heap> {
    let way = way()?;
    let first = kept().take().filter(|first| first.bytes >= bytes);
    let fits = |first: &Kept| way == Way::Window || first.bytes - bytes <= UNUSED_MOST;
    if first.as_ref().is_some_and(fits) {
        return first.map(|first| first.heap);
    }
    match on_the_card(&*driver_of(device)?, way, bytes) {
        Ok(heap) => Some(heap),
        Err(why) => {
            let mb = bytes >> 20;
            match &first {
                Some(first) => tracing::info!(
                    "the title's graphics heap: {mb} MB asked, the first one of {} MB serves as it is: {why}",
                    first.bytes >> 20
                ),
                None => tracing::warn!("the title's graphics heap: no {mb} MB more by {}: {why}", way.name()),
            }
            first.map(|first| first.heap)
        }
    }
}

pub(crate) fn let_go() {
    kept().take();
}

pub(crate) fn line() {
    let [heap, tables] = [way() == Some(Way::Window), tables::in_window()];
    if !(heap || tables) || REPORTS.fetch_add(1, Ordering::Relaxed) % REPORTS_APART != 0 {
        return;
    }
    let Some(driver) = crate::host::made().and_then(|host| driver_of(&host.device)) else { return };
    let room = seen_by_the_processor(&*driver);
    if heap {
        tracing::info!("the title's graphics heap: {room} ({SWITCH})");
    }
    if tables {
        tables::line(&room);
    }
}
