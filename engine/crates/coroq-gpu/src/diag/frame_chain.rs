// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod names;
mod rows;
mod solve;
mod track;

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12CommandList;
use windows::core::{IUnknown, Interface};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use crate::host::frame_time::Origin;
pub use names::{Kind, Name, Role};
use rows::Rows;
use solve::{Full, Link, Reach, Record, Shape};
use track::{Event, Track, What};

pub mod key {
    pub const CARD: u64 = 1;
    pub const CLOCK: u64 = 3;
    pub const LINED: u64 = 5;
    pub const RAN: u64 = 7;
    pub const LANDED: u64 = 9;
    pub const RELAYED: u64 = 11;
    pub const LIGHTING: u64 = 13;
    pub const PHASE_11: u64 = 15;
    pub const TURN: u64 = 17;
    pub const HEAP_PASS: u64 = 19;
    pub const HEAP_HELPERS: u64 = 21;
    pub const HEAP_WORK: u64 = 23;
}

const READ_EVERY: Duration = Duration::from_millis(50);
const LINE: Duration = Duration::from_secs(5);
const SETTLED_MS: i64 = 400;
const KEPT_MS: i64 = 200;
const UNUSED_MS: i64 = 6_000;
const PAUSE_MS: i64 = 1_000;
const MOST_THREADS: usize = 512;
const SAID: usize = 14;
const LEAST_JOB_US: u32 = 10;

static ASKED: LazyLock<Option<std::ffi::OsString>> = LazyLock::new(|| asked(std::env::var_os("COROQ_FRAME_CHAIN").as_deref()));
static ON: LazyLock<bool> = LazyLock::new(|| ASKED.is_some());
static LEAST_JOB: LazyLock<Option<LeastJob>> = LazyLock::new(|| {
    let us = least_job_us(std::env::var("COROQ_FRAME_CHAIN_JOBS_US").ok().as_deref())?;
    file_asked().map(|_| LeastJob { us, ticks: i64::from(us) * frequency() / 1_000_000 })
});
static TRACKS: Mutex<Vec<&'static Track>> = Mutex::new(Vec::new());
static PHASES: OnceLock<&'static [(u32, &'static str)]> = OnceLock::new();
static RECORDED_IN: LazyLock<Option<Mutex<HashMap<usize, Name>>>> = LazyLock::new(|| file_asked().map(|_| Mutex::default()));

thread_local! {
    static TRACK: Cell<Option<&'static Track>> = const { Cell::new(None) };
    static IN_PHASE: Cell<Option<Name>> = const { Cell::new(None) };
    static WAVE: Cell<Wave> = const { Cell::new(Wave { from: 0, opened: 0, waited: 0, frame: 0 }) };
    static UPDATED: Cell<i64> = const { Cell::new(0) };
    static SHORT_JOBS: Cell<ShortJobs> = const { Cell::new(ShortJobs { many: 0, ticks: 0 }) };
}

#[derive(Clone, Copy)]
struct Wave {
    from: i64,
    opened: i64,
    waited: i64,
    frame: u32,
}

#[derive(Clone, Copy)]
struct LeastJob {
    us: u32,
    ticks: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ShortJobs {
    many: u16,
    ticks: u32,
}

impl ShortJobs {
    fn and(self, took: i64) -> ShortJobs {
        let ticks = u32::try_from(took).unwrap_or(u32::MAX);
        ShortJobs { many: self.many.saturating_add(1), ticks: self.ticks.saturating_add(ticks) }
    }
}

fn least_job_us(value: Option<&str>) -> Option<u32> {
    value.and_then(|v| v.trim().parse().ok()).map_or(Some(LEAST_JOB_US), |us| (us > 0).then_some(us))
}

fn asked(value: Option<&OsStr>) -> Option<std::ffi::OsString> {
    let value = value?;
    let text = value.to_string_lossy();
    let off = ["", "0", "off", "false", "no"].iter().any(|s| text.trim().eq_ignore_ascii_case(s));
    (!off).then(|| value.to_owned())
}

fn file_asked() -> Option<&'static OsStr> {
    ASKED.as_deref().filter(|v| v.to_string_lossy().trim() != "1")
}

#[inline]
pub fn on() -> bool {
    *ON
}

pub(super) fn counter() -> i64 {
    let mut ticks = 0i64;
    unsafe { QueryPerformanceCounter(&mut ticks) };
    ticks
}

pub(crate) fn frequency() -> i64 {
    static HZ: LazyLock<i64> = LazyLock::new(|| {
        let mut hz = 0i64;
        unsafe { QueryPerformanceFrequency(&mut hz) };
        hz.max(1)
    });
    *HZ
}

pub(crate) fn cycles() -> u64 {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Threading::GetCurrentThread;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
    }
    let mut cycles = 0u64;
    if unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) } == 0 { 0 } else { cycles }
}

fn program_cycles() -> u64 {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryProcessCycleTime(process: HANDLE, cycles: *mut u64) -> i32;
    }
    let mut cycles = 0u64;
    if unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut cycles) } == 0 { 0 } else { cycles }
}

#[cold]
fn new_track() -> Option<&'static Track> {
    started();
    let mut tracks = TRACKS.lock().unwrap_or_else(|e| e.into_inner());
    if tracks.len() >= MOST_THREADS {
        return None;
    }
    let track: &'static Track = Box::leak(Box::new(Track::new()));
    tracks.push(track);
    drop(tracks);
    TRACK.set(Some(track));
    Some(track)
}

fn put(role: Role, event: Event) {
    if let Some(track) = TRACK.get().or_else(new_track) {
        track.plays(role);
        track.put(event);
    }
}

#[inline]
pub fn mark() -> i64 {
    if on() { counter() } else { 0 }
}

fn wait_over(role: Role, from: i64, key: u64, name: Name) {
    let to = counter();
    if to - from > frequency() / 500_000 {
        put(role, Event { what: What::Waited, name, from, to, key });
    }
}

#[inline]
pub fn waited(from: i64, key: u64) {
    waited_by(from, key, Kind::Rest);
}

#[inline]
pub fn waited_by(from: i64, key: u64, kind: Kind) {
    if from != 0 {
        wait_over(Role::Other, from, key, Name::of(kind));
    }
}

#[inline]
pub fn parked(from: i64, key: u64) {
    if from != 0 {
        wait_over(Role::Job, from, key, Name::default());
    }
}

#[inline]
pub fn passed(from: i64, kind: Kind) {
    if from != 0 {
        wait_over(kind.role(), from, key::CLOCK, Name::of(kind));
    }
}

#[inline]
pub(crate) fn behind_a_lock(lock: u64, ns: u64) {
    if on() {
        lock_over(lock, ns);
    }
}

fn lock_over(lock: u64, ns: u64) {
    let ticks = (ns as i64).saturating_mul(frequency()) / 1_000_000_000;
    wait_over(Role::Other, counter() - ticks, lock, Name::of(Kind::Lock));
}

#[inline]
pub fn wakes(key: u64) {
    if on() {
        let at = counter();
        put(Role::Other, Event { what: What::Woke, from: at, to: at, key, ..Event::default() });
    }
}

#[inline]
pub fn ran(from: i64, name: Name) {
    if from != 0 {
        put(name.kind.role(), Event { what: What::Ran, name, from, to: counter(), key: 0 });
    }
}

pub fn least_job_named_us() -> Option<u32> {
    LEAST_JOB.map(|least| least.us)
}

#[inline]
pub fn job_ran(from: i64, function: u32) {
    if let (Some(least), true) = (*LEAST_JOB, from != 0) {
        put_job(from, function, least.ticks);
    }
}

fn put_job(from: i64, function: u32, least: i64) {
    let to = counter();
    if to - from < least {
        SHORT_JOBS.set(SHORT_JOBS.get().and(to - from));
        return;
    }
    let before = SHORT_JOBS.take();
    let name = Name { id: before.many, ..Name::default() };
    put(Role::Job, Event { what: What::Job, name, from, to, key: u64::from(before.ticks) << 32 | u64::from(function) });
}

#[inline]
pub fn step_ran(from: i64, function: u32) {
    if let (Some(least), true) = (*LEAST_JOB, from != 0) {
        put_step(from, function, least.ticks);
    }
}

fn put_step(from: i64, function: u32, least: i64) {
    let to = counter();
    if to - from >= least {
        put(Role::Job, Event { what: What::Step, from, to, key: u64::from(function), ..Event::default() });
    }
}

pub struct Span {
    from: i64,
    cycles: u64,
    name: Name,
}

impl Drop for Span {
    #[inline]
    fn drop(&mut self) {
        if self.from != 0 {
            let key = cycles().saturating_sub(self.cycles);
            put(self.name.kind.role(), Event { what: What::Ran, name: self.name, from: self.from, to: counter(), key });
        }
    }
}

#[inline]
fn span_named(name: Name) -> Span {
    if on() { Span { from: counter(), cycles: cycles(), name } } else { Span { from: 0, cycles: 0, name } }
}

#[inline]
pub fn span(kind: Kind) -> Span {
    span_named(Name::of(kind))
}

#[inline]
pub(crate) fn phase_here() -> Option<Name> {
    IN_PHASE.get()
}

#[inline]
pub(crate) fn noted(of: Option<Name>) -> Span {
    span_named(Name::noted(of))
}

pub struct Phase {
    from: i64,
    cycles: u64,
    name: Name,
}

#[inline]
pub fn phase(id: u32, part: u8) -> Phase {
    let name = Name::phase(id, part);
    if !on() || IN_PHASE.get().is_some() {
        return Phase { from: 0, cycles: 0, name };
    }
    IN_PHASE.set(Some(name));
    Phase { from: counter(), cycles: cycles(), name }
}

impl Drop for Phase {
    #[inline]
    fn drop(&mut self) {
        if self.from != 0 {
            IN_PHASE.set(None);
            let key = cycles().saturating_sub(self.cycles);
            put(self.name.kind.role(), Event { what: What::Ran, name: self.name, from: self.from, to: counter(), key });
        }
    }
}

pub fn phase_names(names: &'static [(u32, &'static str)]) {
    let _ = PHASES.set(names);
}

#[inline]
pub fn updated() {
    UPDATED.set(mark());
}

#[inline]
pub fn built() {
    ran(UPDATED.replace(0), Name::of(Kind::Built));
}

#[inline]
pub fn phases_begin() {
    let from = mark();
    if from != 0 {
        WAVE.set(Wave { from, opened: 0, waited: 0, frame: super::turns::frame() });
    }
}

pub fn wave_opens(filled: bool, tasks: impl IntoIterator<Item = (u32, u8)>) {
    let mut wave = WAVE.get();
    if wave.from == 0 {
        return;
    }
    let at = counter();
    wave_over(&mut wave, at);
    let before = Name::of(Kind::BeforeWave);
    put(Role::Render, Event { what: What::Ran, name: before, from: wave.from, to: at, key: u64::from(filled) });
    WAVE.set(Wave { from: at, opened: at, waited: at, frame: wave.frame });
    for (place, (id, part)) in tasks.into_iter().enumerate() {
        put(Role::Render, Event { what: What::Queued, name: Name::phase(id, part), from: at, to: at, key: place as u64 });
    }
}

fn wave_over(wave: &mut Wave, at: i64) {
    if wave.opened != 0 {
        let to = wave.waited.min(at);
        let name = Name::of(Kind::Wave);
        put(Role::Render, Event { what: What::Ran, name, from: wave.opened, to, key: u64::from(wave.frame) });
        *wave = Wave { from: to, opened: 0, waited: 0, frame: wave.frame };
    }
}

#[inline]
pub fn wave_waited() {
    let wave = WAVE.get();
    if wave.opened != 0 {
        WAVE.set(Wave { waited: counter(), ..wave });
    }
}

pub fn phases_end() {
    let mut wave = WAVE.replace(Wave { from: 0, opened: 0, waited: 0, frame: 0 });
    if wave.from == 0 {
        return;
    }
    let to = counter();
    let kind = if wave.opened != 0 { Kind::AfterWave } else { Kind::BeforeWave };
    wave_over(&mut wave, to);
    put(Role::Render, Event { what: What::Ran, name: Name::of(kind), from: wave.from, to, key: 0 });
}

pub fn worked(frame: u32) {
    if file_asked().is_some() {
        put_worked(frame);
    }
}

fn put_worked(frame: u32) {
    let (at, name) = (counter(), Name { id: frame as u16, ..Name::default() });
    put(Role::Render, Event { what: What::Worked, name, from: at, to: at, key: program_cycles() });
}

#[inline]
pub(crate) fn sent(at: i64) {
    if on() {
        put(Role::Other, Event { what: What::Sent, from: at, to: at, ..Event::default() });
    }
}

fn recorded_in() -> Option<MutexGuard<'static, HashMap<usize, Name>>> {
    RECORDED_IN.as_ref().map(|lists| lists.lock().unwrap_or_else(|e| e.into_inner()))
}

fn is_of(recorded: &mut HashMap<usize, Name>, list: usize, phase: Option<Name>) {
    match phase {
        Some(phase) => recorded.insert(list, phase),
        None => recorded.remove(&list),
    };
}

fn number(list: &impl Interface) -> usize {
    list.cast::<IUnknown>().map_or(0, |list| list.as_raw() as usize)
}

pub(crate) fn list_opened(list: &impl Interface) {
    if let Some(mut recorded) = recorded_in() {
        is_of(&mut recorded, number(list), IN_PHASE.get());
    }
}

pub(crate) fn list_closed(lists: impl FnOnce() -> [Option<ID3D12CommandList>; 2]) {
    if let Some(mut recorded) = recorded_in() {
        let lists = lists().map(|list| list.as_ref().map(number));
        let phase = IN_PHASE.get().or_else(|| recorded.get(&lists[0]?).copied());
        lists.into_iter().flatten().for_each(|list| is_of(&mut recorded, list, phase));
    }
}

pub(crate) fn holds(sent: i64, lists: &[Option<ID3D12CommandList>]) {
    let Some(recorded) = recorded_in() else { return };
    for (place, list) in lists.iter().flatten().enumerate() {
        if let Some(&phase) = recorded.get(&number(list)) {
            put(Role::Other, Event { what: What::Holds, name: phase, from: sent, to: sent, key: place as u64 });
        }
    }
}

pub(crate) fn card(queue: usize, origin: Origin, sent: i64, from: i64, to: i64) {
    put(Role::Other, Event { what: What::Card, name: Name::card(origin, queue), from, to: to.max(from), key: sent as u64 });
}

fn started() {
    if cfg!(test) {
        return;
    }
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let file = file_asked().and_then(|path| Rows::create(path.as_ref()));
        if let Err(e) = std::thread::Builder::new().name("coroq-frame-chain".into()).spawn(move || follow(file)) {
            tracing::warn!(error = %e, "frame chain: no thread (COROQ_FRAME_CHAIN)");
            return;
        }
        tracing::info!(
            "frame chain: what each image waited for, followed back from its present: two lines every 5 s \
             (COROQ_FRAME_CHAIN=1; a path instead of 1 writes every event there too)"
        );
    });
}

struct Read {
    track: &'static Track,
    events: Vec<Event>,
}

fn read_tracks(threads: &mut Vec<Read>, rows: &mut Option<Rows>) {
    {
        let tracks = TRACKS.lock().unwrap_or_else(|e| e.into_inner());
        let known = threads.len();
        threads.extend(tracks[known..].iter().map(|&track| Read { track, events: Vec::new() }));
    }
    for (n, thread) in threads.iter_mut().enumerate() {
        let events = &mut thread.events;
        thread.track.take(|event| {
            if let Some(rows) = rows {
                rows.event(n, &event);
            }
            if !event.what.only_in_the_file() {
                events.push(event);
            }
        });
    }
}

fn follow(mut rows: Option<Rows>) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    let hz = frequency();
    let mut threads: Vec<Read> = Vec::new();
    let mut since = None;
    let mut due = Instant::now() + LINE;
    loop {
        std::thread::sleep(READ_EVERY);
        read_tracks(&mut threads, &mut rows);
        if Instant::now() < due {
            continue;
        }
        due = Instant::now() + LINE;
        if let Some(rows) = &mut rows {
            rows.threads(threads.iter().map(|t| (t.track.role(), t.track.thread())));
        }
        let now = counter();
        let record = Record::of(Reach::of(hz), threads.iter().map(|t| (t.track.role(), t.events.as_slice())));
        let seen = window(&record, since, now - hz * SETTLED_MS / 1000, hz);
        if let Some((thread, edges)) = &seen {
            let (from, to) = (edges[0], edges[edges.len() - 1]);
            let links = solve::links(&record.chain(*thread, from, to), edges);
            let lost: u64 = threads.iter().map(|t| t.track.lost()).sum();
            say(&links, &record.shape(from, to), edges, hz, lost);
            since = Some(to);
        }
        let kept = match since {
            Some(at) if now - at < hz * UNUSED_MS / 1000 => at - hz * KEPT_MS / 1000,
            _ => now - hz * UNUSED_MS / 1000,
        };
        threads.iter_mut().for_each(|t| t.events.retain(|e| e.to >= kept));
    }
}

fn window(record: &Record, since: Option<i64>, until: i64, hz: i64) -> Option<(usize, Vec<i64>)> {
    let presents = record.presents(since, until);
    let &(first, _) = presents.first()?;
    let &(_, thread) = presents.last()?;
    let before = since.filter(|&at| first - at < hz * PAUSE_MS / 1000);
    let edges: Vec<i64> = before.into_iter().chain(presents.iter().map(|&(at, _)| at)).collect();
    (edges.len() > 1).then_some((thread, edges))
}

fn chain_line(links: &[Link], edges: &[i64], hz: i64, lost: u64, phases: &[(u32, &str)]) -> String {
    let images = edges.len() - 1;
    let ms = |ticks: i64| ticks as f64 * 1e3 / hz as f64 / images as f64;
    let share = |n: usize| (n * 100 + images / 2) / images;
    let mut said: Vec<String> = links
        .iter()
        .take(SAID)
        .map(|l| format!("{} {:.2} ({} %)", l.name.said(phases), ms(l.ticks), share(l.images)))
        .collect();
    if links.len() > SAID {
        let rest: i64 = links[SAID..].iter().map(|l| l.ticks).sum();
        said.push(format!("{} others {:.2}", links.len() - SAID, ms(rest)));
    }
    let lost = if lost == 0 { String::new() } else { format!("; {lost} events lost") };
    format!(
        "frame chain: {:.2} ms an image over {images} images, link by link back from the present, ms an image (share of \
         the images): {}{lost}",
        ms(edges[images] - edges[0]),
        said.join(", ")
    )
}

fn shape_line(shape: &Shape, edges: &[i64], hz: i64) -> Option<String> {
    if shape.images == 0 {
        return None;
    }
    let ms = |ticks: i64| ticks as f64 * 1e3 / hz as f64;
    let at = shape.sums.map(|sum| ms(sum) / shape.images as f64);
    let every = ms(edges[edges.len() - 1] - edges[0]) / (edges.len() - 1) as f64;
    let [updated, begins, opens, closes, ends, sends, sent, lit, done, presents, shown] = at;
    Some(format!(
        "frame chain: a mean image in ms from the start of its update, over {}: update to {updated:.2}, phases {begins:.2} \
         to {ends:.2} with their wave {opens:.2} to {closes:.2}, submissions {sends:.2} to {sent:.2}, the title's lists on \
         the card {lit:.2} to {done:.2}, present {presents:.2} to {shown:.2}; one every {every:.2}, {:.2} at once{}",
        shape.images,
        done.max(shown) / every,
        full_words(&shape.full, shape.images, ms)
    ))
}

fn full_words(full: &Full, images: usize, ms: impl Fn(i64) -> f64) -> String {
    if full.times == 0 {
        return String::new();
    }
    let each = |ticks: i64| ms(ticks) / images as f64;
    format!(
        "; sends stood {:.2} times an image with too many lists in the air, {:.2} ms from {:.2} on: {:.2} of them with the \
         card idle, {:.2} with another thread's send behind",
        full.times as f64 / images as f64,
        each(full.ticks),
        ms(full.from) / full.times as f64,
        each(full.idle),
        each(full.behind)
    )
}

fn say(links: &[Link], shape: &Shape, edges: &[i64], hz: i64, lost: u64) {
    let phases = PHASES.get().copied().unwrap_or_default();
    tracing::info!("{}", chain_line(links, edges, hz, lost, phases));
    if let Some(line) = shape_line(shape, edges, hz) {
        tracing::info!("{line}");
    }
}

#[cfg(test)]
pub(crate) fn chain_for_test(scene: impl Fn(), least: &[(&str, f64)]) {
    const TRIES: u32 = 60;
    let ms = |ticks: i64| ticks as f64 * 1e3 / frequency() as f64;
    let mut told: Vec<(String, f64)> = Vec::new();
    for _ in 0..TRIES {
        let from = counter();
        scene();
        let to = counter();
        let mut threads = Vec::new();
        read_tracks(&mut threads, &mut None);
        let Some(own) = threads.iter().position(|t: &Read| TRACK.get().is_some_and(|own| std::ptr::eq(own, t.track))) else {
            continue;
        };
        let record = Record::of(Reach::of(frequency()), threads.iter().map(|t| (t.track.role(), t.events.as_slice())));
        told = record.chain(own, from, to).iter().map(|p| (p.name.said(&[]), ms(p.to - p.from))).collect();
        let of = |name: &str| -> f64 { told.iter().filter(|(said, _)| said == name).map(|(_, ms)| ms).sum() };
        if least.iter().all(|&(name, ms)| of(name) >= ms) {
            return;
        }
    }
    panic!("in {TRIES} tries never {least:?}, the last was {told:?}");
}

#[cfg(test)]
mod tests;
