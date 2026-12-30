// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod holds;
mod room;

use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_FAIL, E_POINTER, HANDLE, HWND, S_OK};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::CreateEventW;
use windows::core::{Error, HRESULT, IUnknown, Interface, Result};
use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use super::held;
use crate::diag::present_times::{self, Picture, Times};
use crate::diag::turns::Turns;
use crate::presentation::framegen::dlssfg::cadence::{self, Cadence};
use crate::presentation::framegen::dlssfg::{card_pace, pacer_timer, steadied};
use holds::{Holds, Planner, Rate, Screen};
use room::Room;

type Maker = IDXGIFactory2_Vtbl;
type Calls = IDXGISwapChain3_Vtbl;

const SLOTS: usize = 128;
const PATIENCE: Duration = Duration::from_secs(1);
const BUFFERS: u32 = 8;

static PACED: Turns = Turns::of("COROQ_XEFG_MFG_PACE");
const SOONER: &str = "COROQ_XEFG_MIDDLE_SOONER";
const EVEN: &str = "COROQ_XEFG_MIDDLE_EVEN";
const KEPT_FOR: &str = "COROQ_XEFG_KEPT_FOR";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Alone,
    First,
    Second,
}

impl Place {
    fn of(self, interval: Duration, sooner: bool) -> Duration {
        match (self, sooner) {
            (Place::Alone, _) => interval,
            (_, false) => interval / 2,
            (_, true) => interval * 9 / 20,
        }
    }

    fn own(self) -> Picture {
        if self == Place::Second { Picture::Middle } else { Picture::Title }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Asked {
    at: Instant,
    stamp: i64,
    began: i64,
}

#[derive(Clone, Copy)]
struct Opening {
    by: ThreadId,
    last: u32,
    asked: Asked,
    paced: bool,
    number: u64,
    holds: Option<Holds>,
    place: Place,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Turn {
    series: u64,
    nth: u32,
    last: u32,
    asked: Option<Asked>,
    paced: bool,
    number: u64,
    holds: Option<Holds>,
    place: Place,
}

#[derive(Clone, Copy)]
struct Waiting {
    ready: u64,
    turn: Turn,
}

#[derive(Clone, Copy, Default)]
struct Most {
    sum: Duration,
    most: Duration,
}

#[derive(Default)]
struct Tally {
    series: u32,
    by_screen: u32,
    by_card: u32,
    left_out: u32,
    late: u32,
    to_made: Most,
    to_own: Most,
}

struct Shelf {
    chain: Option<IDXGISwapChain3>,
    ready: u64,
    waiting: VecDeque<Waiting>,
    refused: Option<u64>,
    opened: u64,
    opening: Option<Opening>,
    turn: Option<Turn>,
    made: Option<(u64, Instant)>,
    title_made: Option<Instant>,
    asked: Option<Instant>,
    interval: Duration,
    sooner: bool,
    even: bool,
    lag: Option<Duration>,
    cadence: Cadence,
    refresh: Option<Duration>,
    grid: Option<Instant>,
    rate: Rate,
    planner: Planner,
    tally: Tally,
    room: Option<Room>,
}

struct Theirs {
    queue: ID3D12CommandQueue,
    title: ID3D12CommandQueue,
    ready: ID3D12Fence,
    let_go: ID3D12Fence,
    done: ID3D12Fence,
    by_screen: bool,
    alone: bool,
}

impl Theirs {
    fn paces(&self, place: Place) -> bool {
        paced_there(self.alone, place)
    }
}

fn is_sooner() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SOONER);
    let asked = *ASKED.get_or_init(|| {
        let asked = std::env::var(SOONER).map_or(true, |value| value.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            asked,
            "XeSS frame generation: with the image in the middle, at 2x, the pictures of a step are spread over nine tenths of it: the runtime \
             waits half of what separates two presents after each generated picture, and with a whole step on top a slow step would \
             stay slow ({SOONER}=0: over the whole step)"
        );
        asked
    });
    asked && TURNS.on()
}

fn is_even() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(EVEN);
    let asked = *ASKED.get_or_init(|| {
        let asked = std::env::var(EVEN).map_or(true, |value| value.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            asked,
            "XeSS frame generation: where the pictures of a step are spread over nine tenths of it, the image in the middle still \
             comes half a step after the title's ({EVEN}=0: nine twentieths after it, and the title's next one eleven)"
        );
        asked
    });
    asked && TURNS.on()
}

fn kept_for_by(value: Option<&str>) -> u32 {
    value.and_then(|value| value.trim().parse().ok()).filter(|refreshes| (2..=4).contains(refreshes)).unwrap_or(1)
}

fn kept_for() -> u32 {
    static REFRESHES: OnceLock<u32> = OnceLock::new();
    *REFRESHES.get_or_init(|| {
        let refreshes = kept_for_by(std::env::var(KEPT_FOR).ok().as_deref());
        if refreshes > 1 {
            tracing::warn!(
                target: "coroq_gpu::host",
                "XeSS frame generation: with V-Sync, each picture stays for {refreshes} refreshes, as on a slower screen, for a trial ({KEPT_FOR})"
            );
        }
        refreshes
    })
}

fn paced_there(alone: bool, place: Place) -> bool {
    alone || place != Place::Alone
}

struct Behind {
    calls: Calls,
    theirs: Option<Theirs>,
    shelf: Mutex<Shelf>,
    changed: Condvar,
}

unsafe impl Send for Behind {}
unsafe impl Sync for Behind {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    ByScreen,
    ByCard,
    WithTheMiddle,
    Watches,
}

struct Making {
    maker: Maker,
    way: Way,
    title: ID3D12CommandQueue,
}

static MAKER: OnceLock<Making> = OnceLock::new();
static BEHIND: OnceLock<Behind> = OnceLock::new();
static LAST_PACED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

fn inside<R>(call: impl FnOnce() -> R) -> R {
    let before = INSIDE.replace(true);
    let told = call();
    INSIDE.set(before);
    told
}

fn readable(at: *const usize) -> usize {
    let mut region = MEMORY_BASIC_INFORMATION::default();
    let told = unsafe { VirtualQuery(at.cast(), &mut region, size_of::<MEMORY_BASIC_INFORMATION>()) };
    if told == 0 { 0 } else { (region.BaseAddress as usize + region.RegionSize - at as usize) / size_of::<usize>() }
}

unsafe fn takes_calls<T>(object: *mut c_void, change: impl FnOnce(&mut T)) -> Result<(*const usize, T)> {
    let place = object.cast::<*const usize>();
    unsafe {
        let table = place.read();
        let slots = readable(table).min(SLOTS);
        if slots * size_of::<usize>() < size_of::<T>() {
            return Err(Error::new(E_FAIL, "the object's methods cannot be read"));
        }
        let own: &'static mut [usize; SLOTS] = Box::leak(Box::new([0; SLOTS]));
        std::ptr::copy_nonoverlapping(table, own.as_mut_ptr(), slots);
        change(&mut *own.as_mut_ptr().cast::<T>());
        let before = table.cast::<T>().read();
        place.write(own.as_ptr());
        Ok((table, before))
    }
}

pub(super) struct Under<'a> {
    factory: &'a IDXGIFactory2,
    table: *const usize,
}

impl Drop for Under<'_> {
    fn drop(&mut self) {
        unsafe { self.factory.as_raw().cast::<*const usize>().write(self.table) };
    }
}

pub(super) fn under<'a>(factory: &'a IDXGIFactory2, title: &ID3D12CommandQueue, way: Way) -> Option<Under<'a>> {
    let taken = unsafe { takes_calls::<Maker>(factory.as_raw(), |table| table.CreateSwapChainForHwnd = create) };
    match taken {
        Ok((table, before)) => {
            let under = Under { factory, table };
            MAKER.set(Making { maker: before, way, title: title.clone() }).is_ok().then_some(under)
        }
        Err(e) => {
            not_taken(way, &e);
            None
        }
    }
}

fn not_taken(way: Way, e: &Error) {
    let what = if way == Way::Watches { "its pictures are not watched" } else { "the engine does not pace the extra pictures" };
    tracing::warn!(error = %e, "XeSS frame generation: {what}");
}

pub(super) fn there() -> bool {
    BEHIND.get().is_some_and(|behind| held(&behind.shelf).chain.is_some())
}

pub(super) fn lacks_buffers() -> bool {
    let lacks = |behind: &Behind| held(&behind.shelf).room.as_ref().is_some_and(|room| room.lacks_buffers(Instant::now()));
    BEHIND.get().is_some_and(lacks)
}

pub(super) fn asks_for_buffers<R>(lacked: bool, resizes: impl FnOnce() -> R) -> R {
    let tells = |what: fn(&mut Room)| {
        if let Some(behind) = BEHIND.get().filter(|_| lacked)
            && let Some(room) = &mut held(&behind.shelf).room
        {
            what(room);
        }
    };
    tells(Room::asks_for_buffers);
    let told = resizes();
    tells(Room::were_asked_for);
    told
}

pub(crate) fn paces() -> bool {
    LAST_PACED.load(Relaxed) && there()
}

fn refresh() -> Option<Duration> {
    #[cfg(test)]
    if let Some(hz) = std::env::var("COROQ_TEST_XESS_HZ").ok().and_then(|hz| hz.trim().parse::<f64>().ok()) {
        return Some(Duration::from_secs_f64(1.0 / hz));
    }
    crate::host::screen_interval()
}

pub(super) fn begins(generated: u32, place: Place) {
    if let Some(behind) = BEHIND.get() {
        let step = crate::overlay::latency::tick().filter(|_| place != Place::Second);
        let asked = Asked { at: Instant::now(), stamp: present_times::stamp(), began: present_times::began_at(step) };
        behind.opens(refresh(), asked, generated, place);
    }
}

pub(super) fn told() -> Option<String> {
    let behind = BEHIND.get()?;
    let mut shelf = held(&behind.shelf);
    let (tally, refresh) = (std::mem::take(&mut shelf.tally), shelf.refresh);
    let screen = shelf.rate.words(refresh);
    shelf.chain.is_some().then(|| if behind.theirs.is_some() { tally.words(&screen) } else { tally.watched_words() })
}

pub(super) fn ends() {
    let Some(behind) = BEHIND.get() else { return };
    let shelf = held(&behind.shelf);
    let waited = behind.changed.wait_timeout_while(shelf, PATIENCE, |shelf| !shelf.waiting.is_empty());
    let mut shelf = waited.unwrap_or_else(|e| e.into_inner()).0;
    let theirs = behind.theirs.as_ref();
    shelf.lets_all_go(|ready| drop(theirs.map(|theirs| unsafe { theirs.let_go.Signal(ready) })));
    drop((shelf.chain.take(), shelf.room.take()));
}

unsafe extern "system" fn create(
    factory: *mut c_void,
    queue: *mut c_void,
    window: HWND,
    desc: *const DXGI_SWAP_CHAIN_DESC1,
    whole: *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    output: *mut c_void,
    to: *mut *mut c_void,
) -> HRESULT {
    let Some(Making { maker, way, title }) = MAKER.get() else { return E_FAIL };
    let make = |desc: *const DXGI_SWAP_CHAIN_DESC1| unsafe {
        (maker.CreateSwapChainForHwnd)(factory, queue, window, desc, whole, output, to)
    };
    if BEHIND.get().is_some() {
        return make(desc);
    }
    let more = unsafe { desc.as_ref() }
        .filter(|_| way.takes_more_buffers())
        .map(|asked| DXGI_SWAP_CHAIN_DESC1 { BufferCount: buffers_for(asked.BufferCount), ..*asked });
    let mut told = make(more.as_ref().map_or(desc, std::ptr::from_ref));
    if told.is_err() && more.is_some() {
        told = make(desc);
    }
    let made = unsafe { to.as_ref().and_then(|made| IDXGISwapChain1::from_raw_borrowed(made)) }.filter(|_| told.is_ok());
    let Some(chain) = made else { return told };
    let queue = unsafe { IUnknown::from_raw_borrowed(&queue) }.ok_or(Error::from(E_POINTER));
    let theirs = match way {
        Way::Watches => Ok(None),
        way => queue.and_then(|queue| Theirs::on(queue, title, *way)).map(Some),
    };
    if let Err(e) = theirs.and_then(|theirs| unsafe { Behind::new(chain, theirs, desc.as_ref().map_or(0, |asked| asked.BufferCount)) }) {
        not_taken(*way, &e);
    }
    told
}

impl Way {
    fn takes_more_buffers(self) -> bool {
        match self {
            Way::Watches => false,
            Way::WithTheMiddle => super::middle::comes() || !room::only_for_the_middle(),
            Way::ByScreen | Way::ByCard => true,
        }
    }
}

fn buffers_for(asked: u32) -> u32 {
    let word = std::env::var("COROQ_XEFG_MFG_BUFFERS").ok();
    asked.max(word.and_then(|word| word.trim().parse().ok()).unwrap_or(BUFFERS)).min(DXGI_MAX_SWAP_CHAIN_BUFFERS)
}

impl Theirs {
    fn on(queue: &IUnknown, title: &ID3D12CommandQueue, way: Way) -> Result<Theirs> {
        let queue: ID3D12CommandQueue = queue.cast()?;
        unsafe {
            let mut device: Option<ID3D12Device> = None;
            queue.GetDevice(&mut device)?;
            let device = device.ok_or_else(Error::empty)?;
            let fence = || device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE);
            let (ready, let_go, done) = (fence()?, fence()?, fence()?);
            let (by_screen, alone) = (way == Way::ByScreen, way != Way::WithTheMiddle);
            Ok(Theirs { queue, title: title.clone(), ready, let_go, done, by_screen, alone })
        }
    }
}

unsafe extern "system" fn present(chain: *mut c_void, sync: u32, flags: DXGI_PRESENT) -> HRESULT {
    let Some(behind) = BEHIND.get() else { return E_FAIL };
    if INSIDE.get() || flags.contains(DXGI_PRESENT_TEST) {
        return unsafe { (behind.calls.base__.base__.base__.Present)(chain, sync, flags) };
    }
    behind.presents(chain, sync, flags)
}

unsafe extern "system" fn present1(
    chain: *mut c_void,
    sync: u32,
    flags: DXGI_PRESENT,
    more: *const DXGI_PRESENT_PARAMETERS,
) -> HRESULT {
    match BEHIND.get() {
        Some(behind) if INSIDE.get() => unsafe { (behind.calls.base__.base__.Present1)(chain, sync, flags, more) },
        _ => unsafe { present(chain, sync, flags) },
    }
}

unsafe extern "system" fn always_free(_: *mut c_void) -> HANDLE {
    unsafe { CreateEventW(None, true, true, None) }.unwrap_or_default()
}

unsafe extern "system" fn resize(
    chain: *mut c_void,
    count: u32,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    flags: u32,
) -> HRESULT {
    let Some(behind) = BEHIND.get() else { return E_FAIL };
    let resizes = |count| inside(|| unsafe { (behind.calls.base__.base__.base__.ResizeBuffers)(chain, count, width, height, format, flags) });
    if INSIDE.get() || count == 0 {
        return resizes(count);
    }
    let more = if behind.takes_more_buffers() { buffers_for(count) } else { count };
    let mut told = resizes(more);
    let refused = told.is_err() && more != count;
    if refused {
        told = resizes(count);
    }
    if let Some(room) = held(&behind.shelf).room.as_mut().filter(|_| told.is_ok()) {
        room.has(if refused { count } else { more });
    }
    tracing::info!(target: "coroq_gpu::host", asked = count, more, refused, result = ?told, "XeSS frame generation: the buffers made again");
    told
}

unsafe extern "system" fn resize1(
    chain: *mut c_void,
    count: u32,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    flags: u32,
    nodes: *const u32,
    queues: *const *mut c_void,
) -> HRESULT {
    match BEHIND.get() {
        Some(behind) if INSIDE.get() => unsafe {
            (behind.calls.ResizeBuffers1)(chain, count, width, height, format, flags, nodes, queues)
        },
        _ => unsafe { resize(chain, count, width, height, format, flags) },
    }
}

impl Turn {
    fn opens(series: u64, last: u32, asked: Option<Asked>) -> Turn {
        Turn { series, nth: 0, last, asked, paced: true, number: 0, holds: None, place: Place::Alone }
    }

    fn waits(&self) -> bool {
        self.paced && self.last > 0 && self.holds.is_none()
    }
}

impl Shelf {
    fn of(chain: Option<IDXGISwapChain3>) -> Shelf {
        Shelf {
            chain,
            ready: 0,
            waiting: VecDeque::new(),
            refused: None,
            opened: 0,
            opening: None,
            turn: None,
            made: None,
            title_made: None,
            asked: None,
            interval: Duration::from_micros(33_333),
            sooner: false,
            even: false,
            lag: None,
            cadence: Cadence::default(),
            refresh: None,
            grid: None,
            rate: Rate::default(),
            planner: Planner::default(),
            tally: Tally::default(),
            room: None,
        }
    }

    fn turn(&mut self, by: ThreadId) -> Turn {
        let whole = self.turn.is_none_or(|turn| turn.nth >= turn.last);
        let series = self.turn.map_or(0, |turn| turn.series + 1);
        let turn = match (self.opening.take_if(|opening| opening.by == by || whole), self.turn) {
            (Some(Opening { last, asked, paced, number, holds, place, .. }), _) => {
                Turn { paced, number, holds, place, ..Turn::opens(series, last, Some(asked)) }
            }
            (None, Some(turn)) if !whole => Turn { nth: turn.nth + 1, ..turn },
            (None, _) => Turn::opens(series, 0, None),
        };
        self.turn = Some(turn);
        turn
    }

    fn lets_go(&mut self, ready: u64, signals: impl FnOnce(u64)) -> bool {
        let first = self.waiting.front().is_some_and(|front| front.ready == ready);
        if first {
            self.waiting.pop_front();
            signals(ready);
        }
        first
    }

    fn lets_all_go(&mut self, signals: impl FnOnce(u64)) {
        self.waiting.clear();
        signals(self.ready);
    }

    fn due(&mut self, turn: Turn, now: Instant, piled: bool) -> Instant {
        let made = match self.made {
            Some((series, at)) if series == turn.series => at,
            _ if turn.place == Place::Second => {
                self.made = Some((turn.series, now));
                now
            }
            before => {
                let asked = turn.asked.map(|asked| asked.at);
                let since = self.asked.zip(asked).map(|(last, asked)| asked - last).or(before.map(|(_, last)| now - last));
                if let Some(since) = since {
                    self.interval = steadied(self.interval, cadence::clamp_step(since).min(self.interval * 2));
                }
                (self.made, self.asked) = (Some((turn.series, now)), asked);
                now
            }
        };
        if turn.last == 0 {
            return made;
        }
        let lasts = turn.place.of(self.interval, self.sooner && turn.last == 1);
        let half = if self.even { lasts.max(self.interval / 2) } else { lasts };
        let begins = match self.title_made {
            Some(title) if turn.place == Place::Second => made.max(title + half),
            _ => *self.title_made.insert(made),
        };
        let step = lasts / (turn.last + 1);
        let opens_the_second_half = self.even && turn.place == Place::Second && turn.nth == 0;
        let made = if opens_the_second_half { begins } else { made };
        let at = cadence::due_from(self.cadence, [begins, made], turn.nth, turn.last, step, cadence::reuse_by(begins, self.interval, step));
        let Some(shown) = self.cadence.shown else { return at };
        let at = if piled { at.min(shown + step * 3 / 4).max(now) } else { at };
        let late = piled || at.saturating_duration_since(begins + step * turn.nth) > step;
        match self.refresh.map(|refresh| refresh + refresh / 100) {
            Some(refresh) if refresh <= step && (turn.nth == 0 || !late) => at.max(shown + refresh),
            _ => at,
        }
    }
}

impl Most {
    fn adds(&mut self, one: Duration) {
        (self.sum, self.most) = (self.sum + one, self.most.max(one));
    }

    fn ms(&self, of: u32) -> [f64; 2] {
        [self.sum.as_secs_f64() * 1e3 / f64::from(of.max(1)), self.most.as_secs_f64() * 1e3]
    }
}

impl Tally {
    fn watched_words(&self) -> String {
        let [to_own, longest] = self.to_own.ms(self.series);
        format!(
            "{} series, shown by the runtime as they come; from the title's call its own picture was presented {to_own:.1} ms later, {longest:.1} at the longest",
            self.series
        )
    }

    fn words(&self, screen: &str) -> String {
        let ([to_made, _], [to_own, longest]) = (self.to_made.ms(self.series), self.to_own.ms(self.by_screen + self.by_card));
        format!(
            "{} series: {} whose pictures the screen kept as long as it was told ({} pictures left out, the screen being too slow for them), {} whose \
             pictures the card let go one at a time, the others as they came; {} late behind the one before; from the title's call the card had made \
             the series {to_made:.1} ms later, and its own picture was due {to_own:.1} ms later, {longest:.1} at the longest; {screen}",
            self.series, self.by_screen, self.left_out, self.by_card, self.late
        )
    }
}

impl Behind {
    unsafe fn new(made: &IDXGISwapChain1, theirs: Option<Theirs>, asked: u32) -> Result<()> {
        let chain: IDXGISwapChain3 = made.cast()?;
        if chain.as_raw() != made.as_raw() {
            return Err(Error::new(E_FAIL, "the swap chain's newest interface is another object"));
        }
        unsafe {
            tracing::info!(
                target: "coroq_gpu::host",
                buffers = made.GetDesc1()?.BufferCount,
                latency = chain.GetMaximumFrameLatency().unwrap_or(0),
                "XeSS frame generation: {} (COROQ_XEFG_MFG_PACE: screen or card; 1: the runtime itself, 0: as they come)",
                match &theirs {
                    None => "the engine watches when the runtime presents its pictures",
                    Some(Theirs { by_screen: true, .. }) => {
                        "the runtime presents its pictures as it makes them, and the engine tells the screen how long to keep each"
                    }
                    Some(Theirs { alone: true, .. }) => {
                        "the runtime presents its pictures as it makes them, and the card waits before each until the engine lets it go"
                    }
                    Some(_) => {
                        "the runtime paces its pictures itself; with the image in the middle, the card waits before each until the engine \
                         lets it go, and more of them may wait"
                    }
                }
            );
            let alone = theirs.as_ref().is_some_and(|theirs| theirs.alone);
            let room = theirs.as_ref().filter(|_| !alone && room::only_for_the_middle()).and_then(|_| Room::of(&chain, asked, buffers_for));
            let has_no_wait = theirs.is_some() && room.is_none();
            let (_, calls) = takes_calls::<Calls>(chain.as_raw(), |table| {
                table.base__.base__.Present1 = present1;
                table.base__.base__.base__.Present = present;
                if theirs.is_some() {
                    table.base__.base__.base__.ResizeBuffers = resize;
                    table.ResizeBuffers1 = resize1;
                }
                if has_no_wait {
                    table.base__.GetFrameLatencyWaitableObject = always_free;
                }
            })?;
            let shelf = Mutex::new(Shelf { room, ..Shelf::of(Some(chain)) });
            let _ = BEHIND.set(Behind { calls, theirs, shelf, changed: Condvar::new() });
        }
        let work = || {
            if let Some((behind, theirs)) = BEHIND.get().and_then(|behind| Some((behind, behind.theirs.as_ref()?))) {
                behind.lets_each_go(theirs);
            }
        };
        std::thread::Builder::new().name("xess-pictures".to_owned()).spawn(work).map(drop).map_err(|_| {
            ends();
            Error::from(E_FAIL)
        })
    }

    fn opens(&self, refresh: Option<Duration>, asked: Asked, last: u32, place: Place) {
        let by_screen = place == Place::Alone && self.theirs.as_ref().is_some_and(|theirs| theirs.by_screen);
        let screen = refresh.filter(|_| by_screen && last > 0).and_then(|refresh| self.screen(refresh, asked.at));
        let paced = self.theirs.as_ref().is_some_and(|theirs| theirs.paces(place)) && PACED.on();
        LAST_PACED.store(paced, Relaxed);
        let sooner = place != Place::Alone && is_sooner();
        let even = sooner && is_even();
        let mut shelf = held(&self.shelf);
        (shelf.refresh, shelf.sooner, shelf.even) = (refresh, sooner, even);
        shelf.opened += 1;
        if let Some(theirs) = &self.theirs {
            let _ = unsafe { theirs.title.Signal(&theirs.done, shelf.opened) };
        }
        let (interval, ready) = (shelf.interval, asked.at + shelf.lag.unwrap_or(shelf.interval));
        let planned = screen.filter(|_| paced).map(|screen| shelf.planner.plans(&screen, ready, interval, last));
        shelf.tally.series += 1;
        shelf.tally.by_card += u32::from(planned.is_none() && paced && last > 0);
        if let Some(planned) = &planned {
            shelf.tally.by_screen += 1;
            shelf.tally.to_own.adds(planned.own.saturating_duration_since(asked.at));
            shelf.tally.late += u32::from(planned.late);
            shelf.tally.left_out += (0..last).filter(|&nth| planned.holds.of(nth) == 0).count() as u32;
        }
        let (by, number, holds) = (std::thread::current().id(), shelf.opened, planned.map(|planned| planned.holds));
        shelf.opening = Some(Opening { by, last, asked, paced, number, holds, place });
    }

    fn screen(&self, refresh: Duration, now: Instant) -> Option<Screen> {
        let chain = held(&self.shelf).chain.clone()?;
        let (mut stats, mut ticks, mut a_second) = (DXGI_FRAME_STATISTICS::default(), 0, 0);
        let told = unsafe {
            QueryPerformanceFrequency(&mut a_second);
            chain.GetFrameStatistics(&mut stats)
        };
        unsafe { QueryPerformanceCounter(&mut ticks) };
        let told = told.is_ok() && stats.SyncQPCTime > 0;
        let ago = Duration::from_secs_f64((ticks - stats.SyncQPCTime).max(0) as f64 / a_second.max(1) as f64);
        let took = now.checked_sub(ago).filter(|_| told);
        let mut shelf = held(&self.shelf);
        if let Some(at) = took {
            shelf.rate.seen(stats.SyncRefreshCount, at, refresh);
        }
        let took = took.or(shelf.grid).unwrap_or(now);
        shelf.grid = Some(took);
        let since = refresh * stats.SyncRefreshCount.saturating_sub(stats.PresentRefreshCount);
        let shows = took.checked_sub(since).filter(|_| told && stats.PresentCount > 0).map(|at| (stats.PresentCount, at));
        (!shelf.rate.varies()).then_some(Screen { refresh, took, shows })
    }

    fn takes_more_buffers(&self) -> bool {
        let used = || held(&self.shelf).room.as_ref().is_none_or(|room| room.takes_more_buffers(Instant::now()));
        self.theirs.is_some() && (used() || super::middle::comes())
    }

    fn makes_room(&self, chain: &IDXGISwapChain3, asks: impl FnOnce(&mut Room, Instant) -> Option<room::Asked>) {
        let asked = held(&self.shelf).room.as_mut().and_then(|room| asks(room, Instant::now()));
        let Some(done) = asked.map(|asked| asked.is_done(chain)) else { return };
        if let Some(room) = &mut held(&self.shelf).room {
            room.done(done, Instant::now());
        }
    }

    fn presents(&self, chain: *mut c_void, sync: u32, flags: DXGI_PRESENT) -> HRESULT {
        let turn = held(&self.shelf).turn(std::thread::current().id());
        let asked = unsafe { IDXGISwapChain3::from_raw_borrowed(&chain) };
        if let Some(chain) = asked.filter(|_| turn.place != Place::Alone) {
            self.makes_room(chain, Room::opens);
        }
        if let Some(theirs) = &self.theirs {
            self.joins_the_queue(theirs, turn);
        }
        let (sync, flags) = match turn.holds.map(|holds| holds.of(turn.nth)) {
            Some(0) => (0, flags),
            Some(held) => (held, DXGI_PRESENT(flags.0 & !DXGI_PRESENT_ALLOW_TEARING.0)),
            None => (sync * kept_for(), flags),
        };
        let called = present_times::stamp();
        let told = inside(|| unsafe { (self.calls.base__.base__.base__.Present)(chain, sync, flags) });
        let Some(chain) = (unsafe { IDXGISwapChain3::from_raw_borrowed(&chain) }) else { return told };
        let own = turn.nth == turn.last;
        let count = unsafe { chain.GetLastPresentCount() };
        {
            let mut shelf = held(&self.shelf);
            if own && told != S_OK {
                shelf.refused = Some(turn.series);
            }
            if let Ok(count) = count {
                shelf.planner.given(count, sync);
            }
            if let Some(asked) = turn.asked.filter(|_| own && self.theirs.is_none()) {
                shelf.tally.to_own.adds(asked.at.elapsed());
            }
        }
        let way = if turn.holds.is_some() { 1 } else { 2 * u8::from(self.theirs.is_some() && turn.waits()) };
        let [asked, began] = turn.asked.map_or([0; 2], |asked| [asked.stamp, if own { asked.began } else { 0 }]);
        let times = Times { called, asked, way, began };
        let picture = if own { turn.place.own() } else { Picture::Generated };
        if told == S_OK || picture != Picture::Middle {
            present_times::presented_at(chain, picture, times);
        }
        self.makes_room(chain, Room::closes);
        told
    }

    fn joins_the_queue(&self, theirs: &Theirs, turn: Turn) {
        let mut shelf = held(&self.shelf);
        if turn.last == 0 || shelf.chain.is_none() || !(turn.waits() || turn.nth == 0) {
            return;
        }
        let ready = shelf.ready + 1;
        if unsafe { theirs.queue.Signal(&theirs.ready, ready) }.is_err() {
            return;
        }
        shelf.ready = ready;
        if turn.waits() {
            let _ = unsafe { theirs.queue.Wait(&theirs.let_go, ready) };
        }
        shelf.waiting.push_back(Waiting { ready, turn });
        drop(shelf);
        self.changed.notify_all();
    }

    fn waited_for(&self) -> Option<Waiting> {
        let shelf = held(&self.shelf);
        let next = shelf.waiting.front().copied();
        if next.is_none() {
            drop(self.changed.wait(shelf));
        }
        next
    }

    fn lets_each_go(&self, theirs: &Theirs) {
        struct AllGo<'a>(&'a ID3D12Fence);
        impl Drop for AllGo<'_> {
            fn drop(&mut self) {
                let _ = unsafe { self.0.Signal(u64::MAX) };
            }
        }
        let _all_go = AllGo(&theirs.let_go);
        let (event, sleeps_until) = (unsafe { CreateEventW(None, false, false, None) }.ok(), sleeper());
        loop {
            let Some(Waiting { ready, turn }) = self.waited_for() else { continue };
            if !card_pace::reached(&theirs.ready, ready, event) {
                continue;
            }
            let at = {
                let (mut shelf, now) = (held(&self.shelf), Instant::now());
                if let Some(asked) = turn.asked.filter(|_| turn.nth == 0) {
                    let lag = now - asked.at;
                    shelf.tally.to_made.adds(lag);
                    shelf.lag = Some(shelf.lag.map_or(lag, |before| steadied(before, lag.min(before * 2))));
                }
                let next = turn.number + u64::from(turn.place == Place::First);
                let piled = turn.waits() && unsafe { theirs.done.GetCompletedValue() } > next;
                shelf.tally.late += u32::from(piled && turn.nth == turn.last);
                shelf.due(turn, now, piled)
            };
            if turn.waits() {
                sleeps_until(at);
            }
            let mut shelf = held(&self.shelf);
            let let_go = shelf.lets_go(ready, |ready| {
                if turn.waits() {
                    let _ = unsafe { theirs.let_go.Signal(ready) };
                }
            });
            if !let_go {
                continue;
            }
            if turn.waits() {
                pacer_timer::shown(at.elapsed());
                shelf.cadence = Cadence::shown_at(at, Instant::now());
                if let Some(asked) = turn.asked.filter(|_| turn.nth == turn.last) {
                    shelf.tally.to_own.adds(asked.at.elapsed());
                }
            }
            let taken = shelf.refused != Some(turn.series);
            drop(shelf);
            if taken && turn.place != Place::Alone && turn.nth == turn.last {
                crate::overlay::perf::shown(Instant::now(), turn.place == Place::Second);
            }
            self.changed.notify_all();
        }
    }
}

fn sleeper() -> impl Fn(Instant) {
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    }
    let timer = pacer_timer::PacerTimer::new();
    move |at| {
        while Instant::now() < at {
            match &timer {
                Some(timer) => timer.wait(at),
                None => std::thread::sleep(at.saturating_duration_since(Instant::now())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn threads() -> [ThreadId; 2] {
        let them = std::thread::spawn(|| std::thread::current().id()).join().expect("a thread");
        [std::thread::current().id(), them]
    }

    fn turn(shelf: &mut Shelf, by: ThreadId) -> [u64; 3] {
        let turn = shelf.turn(by);
        [turn.series, turn.nth.into(), turn.last.into()]
    }

    fn opening(by: ThreadId, last: u32) -> Option<Opening> {
        let asked = Asked { at: Instant::now(), stamp: 0, began: 0 };
        Some(Opening { by, last, asked, paced: true, number: 0, holds: None, place: Place::Alone })
    }

    fn of(series: u64, nth: u32, last: u32) -> Turn {
        Turn { nth, ..Turn::opens(series, last, None) }
    }

    #[test]
    fn the_program_opens_a_series_and_the_runtime_s_thread_goes_on_with_it() {
        let ([us, them], mut shelf) = (threads(), Shelf::of(None));
        shelf.opening = opening(us, 2);
        assert_eq!([us, them].map(|by| turn(&mut shelf, by)), [[0, 0, 2], [0, 1, 2]]);
        shelf.opening = opening(us, 2);
        assert_eq!([them, us, them, them].map(|by| turn(&mut shelf, by)), [[0, 2, 2], [1, 0, 2], [1, 1, 2], [1, 2, 2]]);
        shelf.opening = opening(us, 1);
        assert_eq!([them, them].map(|by| turn(&mut shelf, by)), [[2, 0, 1], [2, 1, 1]], "a series its own thread opens");
        assert_eq!(turn(&mut shelf, us), [3, 0, 0], "a picture nothing announced");
    }

    #[test]
    fn only_a_picture_of_a_series_nothing_else_holds_waits_on_the_card() {
        let series = of(0, 1, 2);
        assert!(series.waits());
        assert!(!of(0, 0, 0).waits(), "generation is off");
        assert!(!Turn { paced: false, ..series }.waits(), "as they come");
        assert!(!Turn { holds: Some(Holds::default()), ..series }.waits(), "the screen keeps it");
    }

    #[test]
    fn the_runtime_keeps_its_own_pace_where_no_image_in_the_middle_comes() {
        let places = [Place::Alone, Place::First, Place::Second];
        assert_eq!(places.map(|place| paced_there(false, place)), [false, true, true]);
        assert_eq!(places.map(|place| paced_there(true, place)), [true; 3], "the unlocked runtime has no pace of its own");
    }

    #[test]
    fn beside_the_image_in_the_middle_the_pictures_of_a_step_come_closer_and_half_a_step_apart_unless_told() {
        assert_eq!([is_sooner(), is_even()], [true; 2]);
    }

    #[test]
    fn a_trial_keeps_a_picture_for_two_to_four_refreshes_and_nothing_else_does() {
        assert_eq!([None, Some(""), Some("1"), Some("5"), Some("-2"), Some("so")].map(kept_for_by), [1; 6]);
        assert_eq!([Some("2"), Some(" 3 "), Some("4")].map(kept_for_by), [2, 3, 4]);
    }

    #[test]
    fn a_picture_let_go_with_all_the_others_is_not_let_go_again() {
        let (mut shelf, mut signals) = (Shelf::of(None), Vec::new());
        for ready in 1..=4 {
            shelf.ready = ready;
            shelf.waiting.push_back(Waiting { ready, turn: of(0, 0, 2) });
        }
        assert!(shelf.lets_go(1, |ready| signals.push(ready)));
        assert!(!shelf.lets_go(3, |ready| signals.push(ready)), "each in its turn");
        shelf.lets_all_go(|ready| signals.push(ready));
        assert!(!shelf.lets_go(2, |ready| signals.push(ready)), "the fence never goes back while the card waits for more");
        assert_eq!(signals, [1, 4]);
    }

    #[test]
    fn a_series_is_spread_over_the_time_of_a_frame() {
        let (mut shelf, now, frame) = (Shelf::of(None), Instant::now(), Duration::from_millis(12));
        let near = Duration::from_micros(60);
        shelf.interval = frame;
        for series in 0..60u32 {
            let made = now + frame * series;
            for nth in 0..=2u32 {
                let at = shelf.due(of(series.into(), nth, 2), made + Duration::from_micros(u64::from(nth)), false);
                shelf.cadence = Cadence::shown_at(at, at);
                let wanted = made + frame * nth / 3;
                assert!(at + near > wanted && at < wanted + near, "{series}, {nth}: {:?}", at - made);
            }
        }
        let alone = now + frame * 70;
        assert_eq!(shelf.due(of(60, 0, 0), alone, false), alone, "without generation, as soon as it is made");
    }

    #[test]
    fn an_image_in_the_middle_has_the_second_half_of_a_step_however_soon_it_is_made() {
        for (last, drawn_after) in [(1u32, 2u64), (1, 9), (3, 2)] {
            let (mut shelf, now, frame) = (Shelf::of(None), Instant::now(), Duration::from_millis(24));
            shelf.interval = frame;
            let near = Duration::from_micros(60);
            for step in 0..30u32 {
                let title = now + frame * step;
                for (place, made) in [(Place::First, title), (Place::Second, title + Duration::from_millis(drawn_after))] {
                    let second = u32::from(place == Place::Second);
                    let series = u64::from(step * 2 + second);
                    for nth in 0..=last {
                        let asked = Some(Asked { at: made, stamp: 0, began: 0 });
                        let at = shelf.due(Turn { asked, place, ..of(series, nth, last) }, made + Duration::from_micros(u64::from(nth)), false);
                        shelf.cadence = Cadence::shown_at(at, at);
                        let wanted = title + frame / 2 * second + frame / 2 * nth / (last + 1);
                        assert!(at + near > wanted && at < wanted + near, "{last}, {step}, {place:?}, {nth}: {:?}", at - title);
                    }
                }
            }
            assert_eq!(shelf.interval, frame, "from one image of the title to the next");
        }
    }

    fn steps_of_a_title_the_runtime_holds(sooner: bool, even: bool) -> (Duration, Vec<Duration>) {
        let ms = |ms: u64| Duration::from_millis(ms);
        let (mut shelf, start) = (Shelf::of(None), Instant::now());
        (shelf.interval, shelf.sooner, shelf.even) = (ms(45), sooner, even);
        let (mut called, mut own_before, mut asked_before, mut title) = (start, start, start - ms(22), start - ms(45));
        let (mut apart, mut steps, mut shown) = (ms(22), Vec::new(), Vec::new());
        for step in 0..200u64 {
            for (place, work) in [(Place::First, ms(14)), (Place::Second, ms(6))] {
                let asked = called + work;
                let second = u64::from(place == Place::Second);
                if place == Place::First {
                    steps.push(asked - std::mem::replace(&mut title, asked));
                }
                called = asked.max(own_before);
                let made = own_before.max(asked + ms(12));
                let told = Some(Asked { at: asked, stamp: 0, began: 0 });
                let mut goes = |nth: u32, now: Instant| {
                    let at = shelf.due(Turn { asked: told, place, ..of(step * 2 + second, nth, 1) }, now, false).max(now);
                    shelf.cadence = Cadence::shown_at(at, at);
                    shown.push(at);
                    at
                };
                let generated = goes(0, made);
                apart = (apart * 3 + (asked - std::mem::replace(&mut asked_before, asked))) / 4;
                own_before = generated + apart / 2;
                goes(1, own_before);
            }
        }
        (steps[steps.len() - 20..].iter().sum::<Duration>() / 20, shown[shown.len() - 9..].windows(2).map(|two| two[1] - two[0]).collect())
    }

    #[test]
    fn a_slow_step_does_not_keep_the_steps_after_it_slow() {
        let (before, _) = steps_of_a_title_the_runtime_holds(false, false);
        assert!(before > Duration::from_millis(40), "over the whole step it stays about as slow as it was: {before:?}");
        for even in [false, true] {
            let (step, gaps) = steps_of_a_title_the_runtime_holds(true, even);
            assert!(step < Duration::from_millis(37), "{step:?}");
            let quarter = step / 4;
            assert!(gaps.iter().all(|gap| *gap > quarter * 3 / 4 && *gap < quarter * 5 / 4), "{step:?}: {gaps:?}");
        }
    }

    #[test]
    fn the_image_in_the_middle_comes_half_a_step_after_the_title_s_where_the_pictures_are_spread_over_less() {
        let frame = Duration::from_millis(40);
        let after_the_title_s = |even: bool| {
            let (mut shelf, start) = (Shelf::of(None), Instant::now());
            (shelf.interval, shelf.sooner, shelf.even) = (frame, true, even);
            let mut own = Vec::new();
            for step in 0..20u32 {
                let title = start + frame * step;
                for (place, made) in [(Place::First, title), (Place::Second, title + frame / 5)] {
                    let series = u64::from(step * 2 + u32::from(place == Place::Second));
                    for nth in 0..=1 {
                        let asked = Some(Asked { at: made, stamp: 0, began: 0 });
                        let at = shelf.due(Turn { asked, place, ..of(series, nth, 1) }, made + Duration::from_micros(u64::from(nth)), false);
                        shelf.cadence = Cadence::shown_at(at, at);
                        if nth == 1 {
                            own.push(at);
                        }
                    }
                }
            }
            [own[37] - own[36], own[38] - own[37]].map(|gap| gap.as_secs_f64() * 1e3)
        };
        let near = |[one, other]: [f64; 2], wanted: [f64; 2]| (one - wanted[0]).abs() < 0.3 && (other - wanted[1]).abs() < 0.3;
        let (before, now) = (after_the_title_s(false), after_the_title_s(true));
        assert!(near(before, [18.0, 22.0]), "nine twentieths of a step, then eleven: {before:?}");
        assert!(near(now, [20.0, 20.0]), "{now:?}");
    }

    #[test]
    fn at_3x_and_4x_the_pictures_of_a_step_stay_spread_over_the_whole_of_it() {
        let start = Instant::now();
        for (last, whole) in [(1, false), (2, true), (3, true)] {
            let [before, now] = [false, true].map(|sooner| {
                let mut shelf = Shelf::of(None);
                shelf.sooner = sooner;
                let turns = [Place::First, Place::Second].into_iter().enumerate();
                let dues = turns.flat_map(|(series, place)| (0..=last).map(move |nth| Turn { place, ..of(series as u64, nth, last) }));
                dues.map(|turn| {
                    let at = shelf.due(turn, start, false);
                    shelf.cadence = Cadence::shown_at(at, at);
                    at - start
                })
                .collect::<Vec<_>>()
            });
            assert_eq!(before == now, whole, "{last} generated: {before:?}, then {now:?}");
        }
    }

    #[test]
    fn a_long_frame_is_soon_forgotten() {
        let (mut shelf, mut now, frame) = (Shelf::of(None), Instant::now(), Duration::from_millis(12));
        let mut series = 0;
        let mut goes = |shelf: &mut Shelf, step: Duration| {
            (now, series) = (now + step, series + 1);
            shelf.due(of(series, 0, 2), now, false);
            shelf.interval
        };
        for _ in 0..60 {
            goes(&mut shelf, frame);
        }
        let long = goes(&mut shelf, frame * 12);
        assert!(long <= frame * 13 / 10 && long > frame, "a long frame slows the pace by a quarter: {long:?}");
        let after: Vec<Duration> = (0..6).map(|_| goes(&mut shelf, frame)).collect();
        assert!(after[5] < frame * 21 / 20, "six frames later it is forgotten: {after:?}");
    }

    #[test]
    fn the_pace_is_the_title_s_even_while_its_series_are_shown_late() {
        let (mut shelf, start, frame) = (Shelf::of(None), Instant::now(), Duration::from_millis(28));
        shelf.interval = frame;
        for series in 0..30u32 {
            let asked = Some(Asked { at: start + frame * series, stamp: 0, began: 0 });
            shelf.due(Turn { asked, ..of(series.into(), 0, 2) }, start + frame * 3 + frame * 9 / 10 * series, false);
        }
        assert_eq!(shelf.interval, frame, "seen nine tenths of a frame apart, made a frame apart");
        shelf.due(of(30, 0, 2), start + frame * 40, false);
        assert!(shelf.interval > frame, "without the title's calls, from when each is made");
    }

    #[test]
    fn two_pictures_are_a_refresh_apart_where_the_screen_can_show_them_all() {
        let ms = |ms: f64| Duration::from_secs_f64(ms / 1e3);
        let apart = |refresh: Option<f64>| {
            let (mut shelf, now) = (Shelf::of(None), Instant::now());
            (shelf.interval, shelf.refresh) = (ms(30.8), refresh.map(ms));
            shelf.cadence = Cadence::shown_at(now, now);
            shelf.due(of(1, 0, 3), now + ms(1.0), false) - now
        };
        assert_eq!(apart(None), ms(30.8) / 4 * 7 / 8, "an eighth of a step sooner, as it is late");
        assert!(apart(Some(6.944)) > ms(7.0) && apart(Some(6.944)) < ms(7.1), "144 Hz: {:?}", apart(Some(6.944)));
        assert_eq!(apart(Some(16.667)), apart(None), "60 Hz cannot show them all");
    }

    #[test]
    fn pictures_that_piled_up_go_faster_and_the_title_s_own_keep_a_refresh() {
        let ms = |ms: f64| Duration::from_secs_f64(ms / 1e3);
        let (frame, refresh) = (ms(28.8), ms(6.944));
        let lags = |stall: Duration| {
            let (mut shelf, start) = (Shelf::of(None), Instant::now());
            (shelf.interval, shelf.refresh) = (frame, Some(refresh));
            let (mut at, mut lags) = (start, Vec::new());
            for series in 0..40u32 {
                let done = start + frame * series;
                for nth in 0..=2u32 {
                    let now = at.max(done) + if (series, nth) == (6, 0) { stall } else { Duration::ZERO };
                    let (before, asked) = (at, Some(Asked { at: done, stamp: 0, began: 0 }));
                    at = shelf.due(Turn { asked, ..of(series.into(), nth, 2) }, now, now >= done + frame).max(now);
                    shelf.cadence = Cadence::shown_at(at, at);
                    assert!(nth != 0 || series == 0 || at - before >= refresh, "the title's own picture always has a refresh");
                }
                lags.push(at.saturating_duration_since(done + frame * 2 / 3));
            }
            lags
        };
        let late = lags(frame * 3);
        assert!(late[6] > frame * 5 / 2, "three frames late: {:?}", late[6]);
        let recovered = late.iter().skip(6).position(|&lag| lag < frame).expect("it comes back");
        assert!(recovered <= 9, "{recovered} series later there is no whole series too many: {late:?}");
        assert!(late[39] < frame / 2, "nor half of one in the end: {:?}", late[39]);
        assert!(lags(Duration::ZERO).iter().all(|&lag| lag < ms(0.1)), "nothing late, nothing hurried");
    }

    #[test]
    fn the_tally_says_who_kept_the_pictures() {
        let mut tally = Tally { series: 5, by_screen: 3, by_card: 1, left_out: 7, late: 2, ..Tally::default() };
        [40, 60, 20, 80].into_iter().for_each(|ms| tally.to_own.adds(Duration::from_millis(ms)));
        [25, 35].into_iter().for_each(|ms| tally.to_made.adds(Duration::from_millis(ms)));
        let words = tally.words("a screen of 144.00 Hz");
        for told in ["5 series: 3 whose", "(7 pictures", ", 1 whose", "2 late", "12.0 ms later", "50.0 ms later, 80.0", "; a screen of 144.00 Hz"] {
            assert!(words.contains(told), "{told}: {words}");
        }
        let watched = tally.watched_words();
        assert!(watched.contains("5 series, shown by the runtime") && watched.contains("40.0 ms later, 80.0"), "{watched}");
    }

    #[test]
    fn the_swap_chain_never_has_fewer_buffers_than_asked() {
        assert_eq!([2, 3, 12, 40].map(buffers_for), [BUFFERS, BUFFERS, 12, DXGI_MAX_SWAP_CHAIN_BUFFERS]);
    }
}
