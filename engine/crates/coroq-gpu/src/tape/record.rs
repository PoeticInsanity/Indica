// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

mod check;

use super::Hook;
use super::card::{Part, ROOM, STREAMED, Taker, left_by_the_card};
use super::event::{Blob, Event, WORDS};
use super::methods::{self, IN_WORDS, Kept, Method, ROOMS};
use super::pack::{Kind, Reader, Writer};
use super::pages::{self, Pages};
use super::{clock, room, surroundings, taps};
use crate::device::object::{DEVICE, FENCE, This};
use crate::memory::shadow::recorded as copies;
use crate::memory::streamed::card_pieces::recorded as pieces;
use crate::raytracing::structures::recorded as structures;
use crate::submission::descriptor::recorded;
use crate::textures::events::Hosted;
use crate::textures::events::recorded as streamed;
use crate::textures::mips::recorded as handles;
use crate::textures::resource::{self, HostTexture, recorded as placed};

pub(super) const OFF: u8 = 0;
const WHAT_IS_MADE: u8 = 1;
pub(super) const EVERYTHING: u8 = 2;

pub(super) const FILE: &str = "frames.tape";

pub(super) const PHOTOGRAPHED: u64 = 1;
pub(super) const PRESENTED: u64 = 2;
pub(super) const FENCES: u64 = 3;
pub(super) const LAYER: u64 = 4;
pub(super) const SURROUNDINGS: u64 = 5;
pub(super) const ATTACHED: u64 = 6;
pub(super) const AREAS: u64 = 7;
pub(super) const RAYS: u64 = 8;
const ENDED: u64 = 9;

pub(super) const VIEWS: u64 = 0;
pub(super) const SHAPES: u64 = 1;
pub(super) const TEXTURES: u64 = 2;
pub(super) const HANDLES: u64 = 3;
pub(super) const COPIES: u64 = 4;
pub(super) const PIECES: u64 = 5;
pub(super) const LENT: u64 = 6;
pub(super) const FINALS: u64 = 7;
pub(super) const HEAP: u64 = 8;
pub(super) const PLACED: u64 = 9;
pub(super) const PERSISTENT: u64 = 10;
pub(super) const STRUCTURES: u64 = 11;

static PHASE: AtomicU8 = AtomicU8::new(OFF);
static SEEING: AtomicBool = AtomicBool::new(false);
static ORDER: AtomicU64 = AtomicU64::new(1);
static TOLD: AtomicU64 = AtomicU64::new(0);

#[inline]
pub(super) fn phase() -> u8 {
    PHASE.load(Ordering::Relaxed)
}

#[inline]
pub(super) fn seeing() -> bool {
    SEEING.load(Ordering::Relaxed)
}

pub(super) fn see(on: bool) {
    SEEING.store(on, Ordering::Relaxed);
}

fn next() -> u64 {
    ORDER.fetch_add(1, Ordering::Relaxed)
}

const NESTED_MOST: u64 = 1 << 14;

fn around_a_present() -> u64 {
    let first = ORDER.fetch_add(NESTED_MOST + 1, Ordering::Relaxed);
    NESTED.set((first, first + NESTED_MOST));
    first + NESTED_MOST
}

fn noted_at() -> u64 {
    let (at, end) = NESTED.get();
    if at == end {
        return next();
    }
    NESTED.set((at + 1, end));
    at
}

struct ThreadLog {
    number: u16,
    bytes: Mutex<Vec<u8>>,
}

impl ThreadLog {
    fn emptied(&self) -> Vec<u8> {
        std::mem::take(&mut *self.bytes.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

static THREADS: Mutex<Vec<Arc<ThreadLog>>> = Mutex::new(Vec::new());

const FLUSHED_AT: usize = 1 << 20;

thread_local! {
    static LOG: Arc<ThreadLog> = {
        let mut threads = THREADS.lock().unwrap_or_else(|e| e.into_inner());
        let log = Arc::new(ThreadLog { number: threads.len() as u16, bytes: Mutex::new(Vec::new()) });
        threads.push(log.clone());
        log
    };
    static INSIDE: Cell<bool> = const { Cell::new(false) };
    static NESTED: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    static LANDING: Cell<bool> = const { Cell::new(false) };
}

pub(crate) struct Landing(bool);

impl Landing {
    pub(super) fn begins() -> Landing {
        Landing(LANDING.replace(true))
    }
}

impl Drop for Landing {
    fn drop(&mut self) {
        LANDING.set(self.0);
    }
}

fn written(event: Event) {
    TOLD.fetch_add(1, Ordering::Relaxed);
    put(event);
}

fn put(mut event: Event) {
    let _ = LOG.try_with(|log| {
        event.thread = log.number;
        let mut bytes = log.bytes.lock().unwrap_or_else(|e| e.into_inner());
        event.write(&mut bytes);
        if bytes.len() >= FLUSHED_AT
            && let Some(session) = SESSION.get()
        {
            session.file.put(Kind::Events, u64::from(log.number), 0, &std::mem::take(&mut *bytes));
        }
    });
}

fn all_written(file: &Writer) {
    let threads = THREADS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for log in threads {
        let bytes = log.emptied();
        if !bytes.is_empty() {
            file.put(Kind::Events, u64::from(log.number), 0, &bytes);
        }
    }
}

#[inline]
pub(crate) fn note(hook: Hook, words: &[u64], blobs: &[(usize, &[u8])]) {
    if phase() != OFF {
        hooked(hook, words, blobs);
    }
}

#[inline(never)]
fn hooked(hook: Hook, words: &[u64], blobs: &[(usize, &[u8])]) {
    if !hook.always() && phase() < EVERYTHING {
        return;
    }
    if hook == Hook::ObjectGone
        && let Some(session) = SESSION.get()
    {
        session.live().remove(&words[0]);
    }
    written(Event {
        order: noted_at(),
        thread: 0,
        id: hook as u16,
        answer: 0,
        words: words.to_vec(),
        blobs: blobs
            .iter()
            .map(|&(at, bytes)| Blob { owner: IN_WORDS, offset: at as u32, bytes: bytes.to_vec() })
            .collect(),
    });
}

#[inline]
pub(crate) fn note_memory(hook: Hook, words: &[u64], at: usize, len: usize) {
    if phase() == EVERYTHING {
        hooked_memory(hook, words, at, len);
    }
}

#[inline(never)]
fn hooked_memory(hook: Hook, words: &[u64], at: usize, len: usize) {
    let mut bytes = vec![0; len];
    if pages::read(at, &mut bytes) {
        hooked(hook, words, &[(0, &bytes)]);
    } else {
        hooked(hook, words, &[]);
    }
}

#[inline(never)]
pub(super) fn seen(at: usize, len: usize) {
    let mut bytes = vec![0; len];
    if len != 0 && pages::read(at, &mut bytes) {
        put(Event {
            order: noted_at(),
            thread: 0,
            id: Hook::Seen as u16,
            answer: 0,
            words: vec![at as u64, u64::from(LANDING.get())],
            blobs: vec![Blob { owner: IN_WORDS, offset: 0, bytes }],
        });
    }
}

const READ_AT_ONCE: usize = 1 << 20;

fn as_it_was(at: usize, runs: &[(usize, usize)]) -> (u64, Vec<u8>) {
    let (mut listed, mut bytes, mut room) = (Vec::with_capacity(runs.len() * 8), Vec::new(), Vec::new());
    let mut left = runs;
    while let Some(&(first, len)) = left.first() {
        let near = |run: &&(usize, usize)| run.0 >= first && run.0 + run.1 <= first + READ_AT_ONCE.max(len);
        let (these, after) = left.split_at(left.iter().take_while(near).count().max(1));
        left = after;
        let end = these.iter().map(|run| run.0 + run.1).max().unwrap_or(first);
        room.resize(end - first, 0);
        if pages::read(at + first, &mut room) {
            for &(from, len) in these {
                listed.extend_from_slice(&(from as u32).to_le_bytes());
                listed.extend_from_slice(&(len as u32).to_le_bytes());
                bytes.extend_from_slice(&room[from - first..][..len]);
            }
        }
    }
    let count = listed.len() as u64 / 8;
    listed.append(&mut bytes);
    (count, listed)
}

fn as_it_will_be(from: usize, runs: &[(usize, usize)], bytes: &mut Vec<u8>) {
    bytes.reserve(runs.iter().map(|run| 8 + run.1).sum());
    for &(at, len) in runs {
        bytes.extend_from_slice(&(at as u32).to_le_bytes());
        bytes.extend_from_slice(&(len as u32).to_le_bytes());
    }
    for &(at, len) in runs {
        bytes.extend_from_slice(unsafe { std::slice::from_raw_parts((from + at) as *const u8, len) });
    }
}

pub(super) fn landed(at: u64, count: u64, bytes: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let (listed, mut rest) = bytes.split_at_checked(count as usize * 8).unwrap_or_default();
    listed.as_chunks::<4>().0.as_chunks::<2>().0.iter().map_while(move |&[from, len]| {
        let (run, after) = rest.split_at_checked(u32::from_le_bytes(len) as usize)?;
        rest = after;
        Some((at as usize + u32::from_le_bytes(from) as usize, run))
    })
}

#[inline(never)]
pub(super) fn landing(at: usize, from: usize, runs: &[(usize, usize)]) {
    let (count, mut bytes) = as_it_was(at, runs);
    if count != 0 {
        let replaced = bytes.len() as u64;
        as_it_will_be(from, runs, &mut bytes);
        hooked(Hook::Landed, &[at as u64, count, replaced, runs.len() as u64], &[(0, &bytes)]);
    }
}

pub(super) fn tapped(id: u16, words: [u64; WORDS]) -> u64 {
    let Some(method) = methods::of(id) else { return 0 };
    let function = taps::original(method);
    let phase = phase();
    let wanted = phase >= if method.kept == Kept::InFrames { EVERYTHING } else { WHAT_IS_MADE };
    if !wanted || INSIDE.get() {
        return unsafe { taps::call(function, method, &words) };
    }
    INSIDE.set(true);
    let answer = recorded(method, function, words);
    INSIDE.set(false);
    answer
}

fn recorded(method: &'static Method, function: *const (), words: [u64; WORDS]) -> u64 {
    let blobs = unsafe { methods::copied(method, &words) };
    let before = if method.kept == Kept::Present { around_a_present() } else { next() };
    drop(room::named());
    let answer = unsafe { taps::call(function, method, &words) };
    NESTED.set((0, 0));
    let mut event = Event { order: before, thread: 0, id: method.id(), answer, words: words[..=method.args.len()].to_vec(), blobs };
    let rooms = room::named();
    if !rooms.is_empty() {
        let bytes = rooms.iter().flatten().flat_map(|w| w.to_le_bytes()).collect();
        event.blobs.push(Blob { owner: ROOMS, offset: 0, bytes });
    }
    if let Some((at, table)) = method.made() {
        let object = if answer as i32 >= 0 && words[at] != 0 { unsafe { (words[at] as *const This).read() } } else { std::ptr::null() };
        if !object.is_null() {
            taps::watch(table, methods::table_of(object));
            if let Some(session) = SESSION.get() {
                session.live().insert(object as u64, table);
            }
        }
        event.words[at] = object as u64;
        event.order = next();
    } else if let Some(at) = method.view_at() {
        event.answer = crate::submission::descriptor::record_words(words[at]);
    }
    written(event);
    if method.kept == Kept::Present
        && let Some(session) = SESSION.get()
    {
        session.presented();
    }
    answer
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Start {
    Frame(u64),
    Bench { zone: u32, second: i64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) start: Start,
    pub(super) frames: u64,
    pub(super) least_mb: [u64; 2],
}

impl Asked {
    fn read(at: Option<&str>, frames: Option<&str>) -> Result<Asked, String> {
        let start = match at.map(str::trim) {
            None | Some("") => Start::Bench { zone: 2, second: -4 },
            Some(at) => match (at.strip_prefix('@'), at.split_once(':')) {
                (Some(frame), _) => Start::Frame(frame.parse().map_err(|_| format!("not a frame: {at}"))?),
                (None, Some((zone, second))) => Start::Bench {
                    zone: zone.parse().map_err(|_| format!("not a zone: {at}"))?,
                    second: second.parse().map_err(|_| format!("not a second: {at}"))?,
                },
                _ => return Err(format!("neither <zone>:<second> nor @<frame>: {at}")),
            },
        };
        let frames = frames.map_or(Ok(FRAMES), |n| n.trim().parse().map_err(|_| format!("not a number of frames: {n}")))?;
        Ok(Asked { start, frames: frames.clamp(1, 64), least_mb: LEAST_MB })
    }

    fn due(&self) -> bool {
        match self.start {
            Start::Frame(frame) => crate::submission::queue::presented() >= frame,
            Start::Bench { zone, second } => crate::overlay::bench::second_over(zone).is_some_and(|now| now >= second),
        }
    }
}

const FRAMES: u64 = 4;
const BEFORE: u64 = 4;
pub(super) const LEAST_MB: [u64; 2] = [1024, 512];

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Waiting,
    Before(u64),
    Frames(u64),
    Done,
}

pub(super) struct Session {
    folder: PathBuf,
    file: Writer,
    asked: Asked,
    pages: Pages,
    live: Mutex<BTreeMap<u64, usize>>,
    state: Mutex<State>,
    given: Mutex<BTreeMap<u64, Arc<Hosted>>>,
}

static SESSION: OnceLock<Session> = OnceLock::new();

pub fn start() {
    let Some(folder) = std::env::var_os("COROQ_FRAME_RECORD").filter(|v| !v.is_empty()) else { return };
    let read = |name: &str| std::env::var(name).ok();
    let asked = Asked::read(read("COROQ_FRAME_RECORD_AT").as_deref(), read("COROQ_FRAME_RECORD_FRAMES").as_deref());
    match asked.and_then(|asked| begin(Path::new(&folder), asked)) {
        Ok(()) => {}
        Err(e) => tracing::error!("frame recording: not started: {e} (COROQ_FRAME_RECORD)"),
    }
}

fn finished_before(file: &Path) -> bool {
    Reader::open(file).is_ok_and(|reader| reader.of(Kind::Facts).any(|fact| fact.a == ENDED))
}

fn created(folder: &Path) -> Result<Writer, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let file = folder.join(FILE);
    let said = |e: std::io::Error| format!("{}: {e}", file.display());
    if finished_before(&file) {
        return Err(format!("{} is a finished recording: it is kept", file.display()));
    }
    if file.exists() {
        std::fs::remove_file(&file).map_err(said)?;
    }
    Writer::create(&file).map_err(said)
}

pub(super) fn begin(folder: &Path, asked: Asked) -> Result<(), String> {
    let file = created(folder)?;
    tracing::info!(
        folder = %folder.display(),
        ?asked,
        "frame recording: what the title makes is noted from now on (COROQ_FRAME_RECORD)"
    );
    let session = Session {
        folder: folder.to_owned(),
        file,
        asked,
        pages: Pages::new(),
        live: Mutex::new(BTreeMap::new()),
        state: Mutex::new(State::Waiting),
        given: Mutex::new(BTreeMap::new()),
    };
    if SESSION.set(session).is_err() {
        return Err("a recording is under way".to_owned());
    }
    PHASE.store(WHAT_IS_MADE, Ordering::Relaxed);
    if crate::submission::list::notes::on() {
        tracing::info!("frame recording: the title's threads carry out their lists' calls themselves while it goes on, whatever COROQ_LISTS_NOTED says");
    }
    taps::watch(DEVICE, methods::table_of(crate::device::title_device::device()));
    Ok(())
}

pub fn attach(name: &str, file: &Path) {
    if let Some(session) = SESSION.get()
        && let Ok(bytes) = std::fs::read(file)
    {
        session.file.put(Kind::Facts, ATTACHED, 0, &[name.as_bytes(), &[0], &bytes].concat());
    }
}

fn layer() -> Vec<u64> {
    use crate::device::console::{self, Console};
    let series_s = console::current() == Console::SeriesS;
    let shared = crate::memory::card_budget::pool_shared();
    let flags = [crate::device::root_size::is_hooked(), series_s, shared.is_some(), shared == Some(true)];
    let flags = flags.iter().rev().fold(0, |flags, &flag| flags << 1 | u64::from(flag));
    [&pieces::range()[..], &crate::memory::pager::range(), &crate::presentation::display::recorded(), &[flags]].concat()
}

const STILL: u32 = 5;
const STEP: std::time::Duration = std::time::Duration::from_millis(20);
const MOST: std::time::Duration = std::time::Duration::from_secs(3);

fn others_at_rest() -> std::time::Duration {
    let began = std::time::Instant::now();
    let (mut seen, mut still) = (TOLD.load(Ordering::Relaxed), 0);
    while still < STILL && began.elapsed() < MOST {
        std::thread::sleep(STEP);
        let now = TOLD.load(Ordering::Relaxed);
        still = if now == seen { still + 1 } else { 0 };
        seen = now;
    }
    began.elapsed()
}

fn settled() -> (std::time::Duration, u64) {
    let rest = others_at_rest();
    if let Some(host) = crate::host::host() {
        host.execute(&[]);
    }
    if !crate::host::idle() {
        tracing::error!("frame recording: the card did not end its work before its memory is read");
    }
    (rest, next())
}

fn enough_memory(least_mb: u64) -> bool {
    let [private_mb, _, left_mb] = memory_mb();
    if left_mb < least_mb {
        tracing::error!(private_mb, left_mb, least_mb, "frame recording: this PC has too little memory left to go on");
    }
    left_mb >= least_mb
}

fn memory_mb() -> [u64; 3] {
    let [private, most] = crate::memory::commit::private_and_peak();
    [private >> 20, most >> 20, crate::memory::commit::room_now().margin_mb]
}

pub(crate) fn shown(texture: &Arc<HostTexture>, over: &[Arc<HostTexture>], frame: u64) -> bool {
    let planes = std::iter::once(texture).chain(over);
    if super::replaying() {
        crate::diag::card_time::count_timed_frame();
        super::play::shown(planes);
        return true;
    }
    if phase() == EVERYTHING
        && let Some(session) = SESSION.get()
        && let State::Frames(done) = *session.state()
    {
        session.picture(planes, done + 1, frame);
    }
    cfg!(test) && crate::host::host().is_none_or(crate::host::Host::shows_nothing)
}

fn words(words: &[u64]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

struct Held {
    textures: Vec<Arc<Hosted>>,
    buffers: Vec<super::Run>,
    geometry: Vec<super::Run>,
    positions: Vec<super::Run>,
}

#[derive(Default)]
struct Taken {
    parts: Vec<(&'static str, u64, u64)>,
    left_out: u64,
    failed: u64,
}

impl Taken {
    fn of(&mut self, taker: &mut Taker, what: &'static str, take: impl FnOnce(&mut Taker) -> windows::core::Result<()>) {
        let before = (taker.bytes, taker.parts);
        if let Err(e) = take(taker) {
            tracing::error!(error = %e, "frame recording: {what} are not read back to their end");
            self.failed += 1;
        }
        self.parts.push((what, taker.bytes - before.0, taker.parts - before.1));
    }

    fn text(&self) -> String {
        let parts = self.parts.iter().map(|(what, bytes, parts)| format!("{what} {} MB in {parts} parts", bytes >> 20));
        parts.collect::<Vec<_>>().join(", ")
    }
}

fn textures_taken(taker: &mut Taker, wanted: impl Fn(&HostTexture) -> bool) -> windows::core::Result<()> {
    for object in resource::every_texture() {
        if placed::from_tracker(object as This) {
            continue;
        }
        if let Some(made) = resource::made_side(object as This).filter(|made| wanted(&made.0)) {
            taker.made(object as u64, &made)?;
        }
    }
    Ok(())
}

impl Session {
    fn live(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, usize>> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn presented(&self) {
        let state = *self.state();
        let next = match state {
            State::Waiting if self.asked.due() => {
                let [private_mb, most_mb, left_mb] = memory_mb();
                tracing::info!(
                    private_mb,
                    most_mb,
                    left_mb,
                    "frame recording: every call is noted from now on, the picture of the memory follows in {BEFORE} frames"
                );
                PHASE.store(EVERYTHING, Ordering::Relaxed);
                State::Before(BEFORE)
            }
            State::Before(left) if left > 1 => State::Before(left - 1),
            State::Before(_) => {
                let _clock = clock::stopped();
                if enough_memory(self.asked.least_mb[0]) {
                    self.photograph();
                    State::Frames(0)
                } else {
                    self.finished(0);
                    State::Done
                }
            }
            State::Frames(done) => {
                let _clock = clock::stopped();
                let enough = enough_memory(self.asked.least_mb[1]);
                let done = done + u64::from(enough);
                if enough {
                    self.frame(done);
                }
                if enough && done < self.asked.frames {
                    State::Frames(done)
                } else {
                    self.finished(done);
                    State::Done
                }
            }
            state => state,
        };
        *self.state() = next;
    }

    fn photograph(&self) {
        let began = std::time::Instant::now();
        see(true);
        let (rest, order) = settled();
        let facts = [order, u64::from(crate::device::title_device::newer()), self.asked.frames, crate::submission::queue::presented()];
        self.file.put(Kind::Facts, PHOTOGRAPHED, 0, &words(&facts));
        self.file.put(Kind::Facts, SURROUNDINGS, 0, surroundings::now().as_bytes());
        self.file.put(Kind::Facts, LAYER, 0, &words(&layer()));
        let areas: Vec<u64> = super::areas().iter().flat_map(|&(at, len)| [at as u64, len as u64]).collect();
        self.file.put(Kind::Facts, AREAS, 0, &words(&areas));
        let full = crate::raytracing::reflections::full_resolution();
        self.file.put(Kind::Facts, RAYS, 0, &words(&[u64::from(full)]));
        let read = self.pages.saved(&self.file, Kind::Memory, 0);
        let pages = began.elapsed();
        self.file.put(Kind::Facts, FENCES, 0, &words(&self.fences()));
        let held = self.tables(0);
        let taken = self.contents(0, held);
        let [private_mb, most_mb, left_mb] = memory_mb();
        tracing::info!(
            ?read,
            private_mb,
            most_mb,
            left_mb,
            rest_ms = rest.as_millis() as u64,
            pages_seconds = pages.as_secs_f32(),
            seconds = began.elapsed().as_secs_f32(),
            file_mb = self.file.sizes()[1] >> 20,
            "frame recording: the title's memory and what only the card holds are written"
        );
        self.checked(&read, &taken);
    }

    fn given(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, Arc<Hosted>>> {
        self.given.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tables(&self, frame: u64) -> Held {
        let put = |table: u64, bytes: &[u8]| self.file.put(Kind::Tables, table, frame, bytes);
        put(VIEWS, &recorded::views_out());
        put(LENT, &words(&crate::memory::regions::recorded()));
        put(FINALS, &words(&crate::memory::finals::recorded()));
        put(HEAP, &words(&crate::memory::fed_heap::recorded::facts()));
        put(PLACED, &words(&placed::placed_rows()));
        put(PERSISTENT, &crate::submission::tablefill::recorded::persistent());
        let (rows, mut textures) = streamed::rows();
        put(TEXTURES, &words(&rows));
        let (rows, handed) = handles::rows();
        put(HANDLES, &words(&rows));
        textures.extend(handed);
        let (rows, buffers) = copies::rows();
        put(COPIES, &words(&rows));
        let (rows, geometry) = pieces::rows();
        put(PIECES, &words(&rows));
        let (rows, positions) = structures::rows(frame == 0);
        put(STRUCTURES, &words(&rows));
        let given = self.given();
        textures.retain(|hosted| hosted.sent() && !given.contains_key(&streamed::name(hosted)));
        Held { textures, buffers, geometry, positions }
    }

    fn fences(&self) -> Vec<u64> {
        let live = self.live();
        let fences = live.iter().filter(|(_, table)| **table == FENCE);
        fences.flat_map(|(&at, _)| [at, crate::device::fence::value(at as This)]).collect()
    }

    fn contents(&self, frame: u64, held: Held) -> Taken {
        let mut taken = Taken::default();
        let put = |part: &Part, name: u64, bytes: &[u8]| self.file.put(part.kind(), name, frame | u64::from(part.owner) << 16, bytes);
        let Some(mut taker) = crate::host::host().and_then(|host| Taker::new(host, ROOM, &put)) else {
            tracing::error!("frame recording: no room to read the card's memory back");
            return taken;
        };
        if frame == 0 {
            taken.of(&mut taker, "the title's textures", |taker| textures_taken(taker, |_| true));
            taken.of(&mut taker, "copies of the title's buffers", |taker| held.buffers.iter().try_for_each(|run| taker.run(run)));
            taken.of(&mut taker, "streamed geometry", |taker| held.geometry.iter().try_for_each(|run| taker.run(run)));
            taken.of(&mut taker, "triangles of the structures", |taker| held.positions.iter().try_for_each(|run| taker.run(run)));
        }
        let mut given = self.given();
        taken.of(&mut taker, "streamed textures", |taker| {
            for hosted in &held.textures {
                let name = streamed::name(hosted);
                if given.insert(name, hosted.clone()).is_none()
                    && let Some(texture) = hosted.made()
                {
                    taker.resting(STREAMED, name, texture, hosted.rest(), hosted.clone())?;
                }
            }
            Ok(())
        });
        drop(given);
        taken.left_out = taker.left_out;
        if let Err(e) = taker.finished() {
            tracing::error!(error = %e, "frame recording: the card's memory is not read back to its end");
            taken.failed += 1;
        }
        taken
    }

    fn after(&self, frame: u64, buffers: &[super::Run]) -> Taken {
        let mut taken = Taken::default();
        if frame != 1 && frame != self.asked.frames {
            return taken;
        }
        let put = |part: &Part, name: u64, bytes: &[u8]| self.file.put(Kind::After, name, part.key(frame), bytes);
        let Some(mut taker) = crate::host::host().and_then(|host| Taker::new(host, ROOM, &put)) else {
            tracing::error!("frame recording: no room to read what a frame left on the card");
            return taken;
        };
        taken.of(&mut taker, "textures the card writes", |taker| textures_taken(taker, left_by_the_card));
        taken.of(&mut taker, "buffers only the card has", |taker| {
            buffers.iter().filter(|run| run.more_than_a_copy()).try_for_each(|run| taker.run(run))
        });
        if let Err(e) = taker.finished() {
            tracing::error!(error = %e, "frame recording: what a frame left on the card is not read back to its end");
        }
        taken
    }

    fn picture<'a>(&self, planes: impl Iterator<Item = &'a Arc<HostTexture>>, number: u64, frame: u64) {
        let put = |_: &Part, name: u64, bytes: &[u8]| self.file.put(Kind::Shown, name, number, bytes);
        let taken = crate::host::host().and_then(|host| Taker::new(host, 0, &put)).map(|taker| taker.pictures(planes));
        if !matches!(taken, Some(Ok(_))) {
            tracing::error!(frame, "frame recording: the picture shown is not read back");
        }
    }

    fn frame(&self, number: u64) {
        let (rest, order) = settled();
        let read = self.pages.saved(&self.file, Kind::Changed, number);
        let presented = crate::submission::queue::presented();
        let mut held = self.tables(number);
        let buffers = std::mem::take(&mut held.buffers);
        let taken = self.contents(number, held);
        let after = self.after(number, &buffers);
        all_written(&self.file);
        self.file.put(Kind::Tables, SHAPES, number, &recorded::shapes_out());
        self.file.put(Kind::Facts, PRESENTED, number, &words(&[order, presented]));
        let [private_mb, most_mb, left_mb] = memory_mb();
        tracing::info!(
            number,
            ?read,
            private_mb,
            most_mb,
            left_mb,
            taken = taken.text(),
            after = after.text(),
            rest_ms = rest.as_millis() as u64,
            "frame recording: a frame is written"
        );
    }

    fn finished(&self, frames: u64) {
        see(false);
        PHASE.store(OFF, Ordering::Relaxed);
        THREADS.lock().unwrap_or_else(|e| e.into_inner()).iter().for_each(|log| drop(log.emptied()));
        if frames == 0 {
            tracing::error!(emptied = self.file.emptied().is_ok(), "frame recording: NOT TAKEN, the game goes on without it");
            return;
        }
        self.file.put(Kind::Facts, ENDED, 0, &words(&[frames]));
        let flushed = self.file.flush().map_err(|e| e.to_string());
        let [raw, packed] = self.file.sizes().map(|n| n >> 20);
        match self.file.failed().map_or(flushed, Err) {
            Ok(()) => tracing::info!(
                folder = %self.folder.display(),
                frames,
                asked = self.asked.frames,
                raw_mb = raw,
                file_mb = packed,
                "frame recording: DONE, the game may be closed"
            ),
            Err(e) => tracing::error!("frame recording: FAILED, the file is not complete: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_is_a_second_of_a_zone_or_a_frame() {
        let bench = |zone, second| Start::Bench { zone, second };
        let asked = |start, frames| Ok(Asked { start, frames, least_mb: LEAST_MB });
        assert_eq!(Asked::read(None, None), asked(bench(2, -4), FRAMES));
        assert_eq!(Asked::read(Some("4:12"), Some("6")), asked(bench(4, 12), 6));
        assert_eq!(Asked::read(Some("@300"), Some("0")), asked(Start::Frame(300), 1));
        for wrong in ["4", "a:1", "2:b", "@", "@x"] {
            assert!(Asked::read(Some(wrong), None).is_err(), "{wrong}");
        }
        assert!(Asked::read(None, Some("many")).is_err());
    }

    #[test]
    fn what_a_landing_replaces_is_kept_byte_for_byte() {
        let memory: Vec<u8> = (0..3 * READ_AT_ONCE).map(|n| (n * 7 % 251) as u8).collect();
        let at = memory.as_ptr() as usize;
        let runs = [(3, 5), (40, 1), (READ_AT_ONCE + 9, 2 * READ_AT_ONCE - 9), (0, 2)];
        let (count, bytes) = as_it_was(at, &runs);
        let kept: Vec<_> = landed(at as u64, count, &bytes).collect();
        let wanted = runs.map(|(from, len)| (at + from, &memory[from..from + len]));
        assert!(kept == wanted);
        assert_eq!(landed(at as u64, 9, &bytes[..20]).count(), 0);
    }

    #[test]
    fn a_finished_recording_is_never_written_over() {
        let folder = std::env::temp_dir().join(format!("coroq-tape-again-{}", std::process::id()));
        let begun = created(&folder).expect("a first file");
        begun.put(Kind::Facts, PRESENTED, 1, &[1; 100]);
        drop(begun);
        let again = created(&folder).expect("one that was cut short is replaced");
        assert_eq!(Reader::open(&folder.join(FILE)).expect("empty").chunks.len(), 0);
        again.put(Kind::Facts, ENDED, 0, &[1; 100]);
        drop(again);
        assert!(created(&folder).is_err_and(|e| e.contains("finished recording")));
        std::fs::remove_dir_all(&folder).expect("removed");
    }
}
