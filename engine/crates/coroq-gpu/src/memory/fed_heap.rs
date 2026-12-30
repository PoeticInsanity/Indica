// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::{CopyClass, CopyLent, CopyUp};
use crate::memory::shadow::Shadow;
use crate::memory::staging::{Made, Piece, Staging, Want};

mod card_written;
pub(crate) mod coalesce;
mod direct;
pub(crate) mod fetched;
pub mod frame_pages;
pub mod image_heaps;
mod kept;
mod lanes;
pub mod lasting;
pub(crate) mod look_alikes;
mod owed;
pub(crate) mod recorded;
mod room;
pub(crate) mod shut;
mod tally;
pub mod title_memory;
mod touched;
use kept::Kept;
pub(crate) use lanes::lane_counts;
use lasting::Held;
use owed::Owed;

fn lanes_on() -> bool {
    lanes::on() && !direct::wanted()
}

pub(crate) fn in_place_asked() -> bool {
    direct::wanted()
}

pub(crate) fn in_place() -> bool {
    direct::in_use()
}

fn track_heap_cuts(requested: bool, heap: &OnceLock<Arc<Shadow>>) -> bool {
    requested && heap.get().is_none_or(|shadow| shadow.fed_mapping().is_some())
}

pub(crate) fn cut(number: u64) -> bool {
    if !track_heap_cuts(direct::wanted(), &FED) {
        if crate::host::gpu_upload::object_direct() || crate::host::gpu_upload::taken_direct() {
            let _feed = feed();
            direct::cut_locked(number);
            return true;
        }
        return false;
    }
    let epoch = {
        let _feed = feed();
        direct::cut_locked(number)
    };
    direct::wait_written(epoch);
    true
}

pub(crate) fn executed(number: u64) {
    direct::executed(number);
}

pub(crate) fn direct_cut_if_sent() -> Option<u64> {
    direct::cut_if_sent()
}

pub(crate) fn direct_may_write(copy: u64, direct: u64, finished: u64, cut: u64) -> bool {
    direct::may_write(copy, direct, finished, cut)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    WriteBack,
    Flip,
    TransientRelease,
    TransientKick,
    TransientRetired,
    Material,
    RecordPool,
    InstanceLists,
    Layer,
}

const EVENTS: usize = 9;

static HOOKED: AtomicBool = AtomicBool::new(false);

static NOT_FED: AtomicBool = AtomicBool::new(false);

pub fn hooked() {
    HOOKED.store(true, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStage {
    NotBegun,
    Midway,
    HeapsDone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LateJob {
    pub stage: JobStage,
    pub next_frame_open: bool,
}

static LATE_SEAL: OnceLock<fn() -> Option<LateJob>> = OnceLock::new();

pub fn set_late_seal(seal: fn() -> Option<LateJob>) {
    let _ = LATE_SEAL.set(seal);
}

fn late_seal_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PRESENT_SEALS_HEAPS").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            on,
            "the fed graphics heap: when a present comes before the title's job that writes the frame's heaps back, the \
             present {} (COROQ_PRESENT_SEALS_HEAPS)",
            if on { "sends them to the card itself" } else { "lets the frame run on what the card has of them" }
        );
        on
    })
}

pub(crate) fn seal_late() -> Option<LateJob> {
    let seal = LATE_SEAL.get()?;
    if (on() || title_memory::stands()) && late_seal_on() { seal() } else { None }
}

pub fn on() -> bool {
    HOOKED.load(Ordering::Relaxed) && !NOT_FED.load(Ordering::Acquire) && !title_memory::stands()
}

pub(crate) fn feeding(start: u64, len: u64) -> bool {
    if NOT_FED.load(Ordering::Acquire) {
        return false;
    }
    if made() {
        return true;
    }
    if !HOOKED.load(Ordering::Relaxed) {
        refused(
            start,
            len,
            "the heap events' hooks, the title's statements that a range of the heap is written, are not all in \
             for this build (`apps/coroq` `heap_events`)",
        );
        return false;
    }
    if !crate::textures::views::title_pages::shown(start as usize, len as usize) {
        refused(start, len, "the runtime's views do not show all of its memory");
        return false;
    }
    true
}

pub(crate) fn refused(start: u64, len: u64, why: &str) {
    if !NOT_FED.swap(true, Ordering::AcqRel) {
        crate::host::gpu_upload::by_driver::let_go();
        tracing::warn!("the title's graphics heap {start:#x}+{len:#x} is not fed, its buffers have host copies of their own: {why}");
    }
}

pub(crate) fn made() -> bool {
    RANGE[1].load(Ordering::Acquire) != 0
}

pub(crate) fn beside(start: u64, len: u64) {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        tracing::warn!(
            "the title's graphics heap: a title buffer {start:#x}+{len:#x} outside the fed heap's range has a host copy of its own (said once)"
        )
    });
}

struct Queued {
    buffer: ID3D12Resource,
    offset: u64,
    arena: Option<usize>,
    at: u64,
    len: u64,
    fill: Option<(&'static Filler, u64)>,
    cut: bool,
    order: u64,
}

pub(crate) struct Filler {
    ticket: AtomicU64,
    sleepers: AtomicU32,
}

const SPINS: u32 = 512;
const YIELDS: u32 = 64;
const SLEEP_MS: u32 = 50;

impl Filler {
    const fn new() -> Self {
        Self {
            ticket: AtomicU64::new(0),
            sleepers: AtomicU32::new(0),
        }
    }

    fn filling(&self, ticket: u64) -> bool {
        self.ticket.load(Ordering::Acquire) == ticket
    }

    fn done(&self) {
        self.ticket.store(0, Ordering::SeqCst);
        if self.sleepers.load(Ordering::SeqCst) != 0 {
            wake(&self.ticket);
        }
    }

    fn wait(&self, ticket: u64) -> bool {
        let (waited, slept) = self.wait_with(ticket, SPINS, YIELDS, fill_sleep());
        if slept > 0 {
            fill_count(SLEPT, 1);
            fill_count(SLEPT_NS, slept);
        }
        waited
    }

    fn wait_with(&self, ticket: u64, spins: u32, yields: u32, sleep: bool) -> (bool, u64) {
        let waited = self.filling(ticket);
        let (mut spun, mut yielded, mut slept) = (0u32, 0u32, 0u64);
        while self.filling(ticket) {
            if spun < spins {
                std::hint::spin_loop();
                spun += 1;
            } else if !sleep || yielded < yields {
                std::thread::yield_now();
                yielded += 1;
            } else {
                slept += self.sleep(ticket);
            }
        }
        (waited, slept)
    }

    fn sleep(&self, ticket: u64) -> u64 {
        let start = std::time::Instant::now();
        self.sleepers.fetch_add(1, Ordering::SeqCst);
        if self.ticket.load(Ordering::SeqCst) == ticket {
            sleep_on(&self.ticket, ticket, SLEEP_MS);
        }
        self.sleepers.fetch_sub(1, Ordering::SeqCst);
        start.elapsed().as_nanos() as u64
    }
}

#[cfg(windows)]
fn sleep_on(at: &AtomicU64, value: u64, ms: u32) {
    use windows_sys::Win32::System::Threading::WaitOnAddress;
    unsafe {
        WaitOnAddress(
            at.as_ptr().cast(),
            (&raw const value).cast(),
            size_of::<u64>(),
            ms,
        );
    }
}

#[cfg(not(windows))]
fn sleep_on(_at: &AtomicU64, _value: u64, ms: u32) {
    std::thread::sleep(std::time::Duration::from_millis(u64::from(ms.min(1))));
}

#[cfg(windows)]
fn wake(at: &AtomicU64) {
    use windows_sys::Win32::System::Threading::WakeByAddressAll;
    unsafe { WakeByAddressAll(at.as_ptr().cast()) }
}

#[cfg(not(windows))]
fn wake(_at: &AtomicU64) {}

pub(crate) fn fill_sleep() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_FEED_FILL_SLEEP").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "the fed graphics heap: a wait for a filler sleeps once its yields are spent"
        );
        on
    })
}

thread_local! {
    static FILLER: &'static Filler = Box::leak(Box::new(Filler::new()));
}

#[derive(Clone, Copy)]
struct Fill {
    from: usize,
    to: usize,
    filler: &'static Filler,
    ticket: u64,
}

pub(crate) fn fill_out() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_FEED_FILL_OUT").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "the fed graphics heap: an announcement's bytes are taken after the feed's lock is let go, in the order of the \
             announcements, a range that meets one still being taken under the lock once that one is done \
             (COROQ_FEED_FILL_OUT=0: all under the lock, as before)"
        );
        on
    })
}

fn meets_filling(filling: &[Fill], from: usize, to: usize) -> bool {
    filling.iter().any(|f| f.from < to && from < f.to && f.filler.filling(f.ticket))
}

fn wait_every(met: &[Fill]) -> bool {
    met.iter().fold(false, |waited, g| g.filler.wait(g.ticket) | waited)
}

struct Heap {
    start: usize,
    end: usize,
    shadow: Arc<Shadow>,
}

struct Feed {
    heap: Option<Heap>,
    queued: Vec<Queued>,
    staging: Staging,
    direct: usize,
    before_fill: u64,
    cards_own: Vec<(usize, usize)>,
    filling: Vec<Fill>,
    ticket: u64,
    kept: Kept,
    owed: Owed,
}

static FEED: Mutex<Feed> = Mutex::new(Feed {
    heap: None,
    queued: Vec::new(),
    staging: Staging::new("upload memory of the fed graphics heap", uploads_made),
    direct: 0,
    before_fill: 0,
    cards_own: Vec::new(),
    filling: Vec::new(),
    ticket: 0,
    kept: Kept::new(),
    owed: Owed::new(),
});

const IN_PLACE_MOST: usize = 8;

struct InPlace {
    at: [(usize, *mut u8, usize); IN_PLACE_MOST],
    n: usize,
}

impl InPlace {
    const fn new() -> Self {
        Self { at: [(0, std::ptr::null_mut(), 0); IN_PLACE_MOST], n: 0 }
    }

    fn full(&self) -> bool {
        self.n == IN_PLACE_MOST
    }

    fn push(&mut self, write: (usize, *mut u8, usize)) {
        self.at[self.n] = write;
        self.n += 1;
    }

    fn writes(&self) -> &[(usize, *mut u8, usize)] {
        &self.at[..self.n]
    }
}

fn feed() -> std::sync::MutexGuard<'static, Feed> {
    FEED.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn sweep_uploads(now: u64) {
    if let Ok(mut feed) = FEED.try_lock() {
        feed.staging.sweep_idle(now);
    }
}

fn feed_counted(lock: crate::diag::lock_waits::Lock) -> std::sync::MutexGuard<'static, Feed> {
    crate::diag::lock_waits::lock(lock, &FEED)
}

static RANGE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

static QUEUED: AtomicBool = AtomicBool::new(false);

static COUNTS: [AtomicU64; 2 * EVENTS + 6] = [const { AtomicU64::new(0) }; 2 * EVENTS + 6];
const REFUSED: usize = 2 * EVENTS;
const DROPPED: usize = 2 * EVENTS + 2;
const FAULTED: usize = 2 * EVENTS + 4;
#[cfg(feature = "diagnostics")]
const HELD_US: usize = 2 * EVENTS + 5;

static FILLS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
const FILLED_OUT: usize = 0;
const FILLED_MET: usize = 1;
const SEND_WAITED: usize = 2;
#[cfg(feature = "diagnostics")]
const FILL_HELD_NS: usize = 3;
const FILL_WAIT_NS: usize = 4;
const SLEPT: usize = 5;
const SLEPT_NS: usize = 6;

fn fill_count(at: usize, n: u64) {
    FILLS[at].fetch_add(n, Ordering::Relaxed);
}

pub(crate) fn fills() -> [u64; 7] {
    let waited = crate::diag::lock_waits::waited_ns(crate::diag::lock_waits::Lock::FeedAnnounce);
    std::array::from_fn(|i| match i {
        FILL_WAIT_NS => waited.saturating_sub(FILLS[i].swap(waited, Ordering::Relaxed)),
        _ => FILLS[i].swap(0, Ordering::Relaxed),
    })
}

struct HeldTimer(#[cfg(feature = "diagnostics")] std::time::Instant);

impl HeldTimer {
    #[inline]
    fn start() -> Self {
        Self(
            #[cfg(feature = "diagnostics")]
            std::time::Instant::now(),
        )
    }

    #[inline]
    fn stop(self) {
        #[cfg(feature = "diagnostics")]
        {
            let held = self.0.elapsed();
            count(HELD_US, held.as_micros() as u64);
            fill_count(FILL_HELD_NS, held.as_nanos() as u64);
        }
    }
}

fn count(at: usize, n: u64) {
    COUNTS[at].fetch_add(n, Ordering::Relaxed);
}

static MADE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn uploads_made(arena: bool, bytes: u64) {
    let i = usize::from(!arena);
    MADE[i].fetch_add(1, Ordering::Relaxed);
    MADE[2 + i].fetch_add(bytes, Ordering::Relaxed);
}

fn take(src: usize, dst: *mut u8, len: usize) {
    let _apart = lasting::sent_apart(src, src + len);
    taken(src, dst, len);
}

fn taken(src: usize, dst: *mut u8, len: usize) {
    if crate::memory::safe_copy::copy_known(src as *const u8, dst, len) {
        return;
    }
    count(FAULTED, 1);
    let into = unsafe { std::slice::from_raw_parts_mut(dst, len) };
    if !crate::host::read_title(src as *const u8, into) {
        into.fill(0);
    }
}

impl Feed {
    fn queue(
        &mut self,
        (start, from, to): (usize, usize, usize),
        made: &mut Option<Made>,
        order: u64,
        by: Held,
    ) -> Result<(), Want> {
        let len = (to - from) as u64;
        let Piece { buffer, offset, data, arena } = self.staging.cut_from(len, made)?;
        if self.direct != 0 {
            direct::queued(from - start, to - start);
        }
        by.take(from, data, to - from);
        self.queued.push(Queued {
            buffer,
            offset,
            arena,
            at: (from - start) as u64,
            len,
            fill: None,
            cut: true,
            order,
        });
        QUEUED.store(true, Ordering::Release);
        Ok(())
    }

    fn queue_later(
        &mut self,
        (start, from, to): (usize, usize, usize),
        made: &mut Option<Made>,
        filler: &'static Filler,
        (ticket, order): (u64, u64),
    ) -> Result<*mut u8, Want> {
        let len = (to - from) as u64;
        let Piece { buffer, offset, data, arena } = self.staging.cut_from(len, made)?;
        if self.direct != 0 {
            direct::queued(from - start, to - start);
        }
        self.queued.push(Queued {
            buffer,
            offset,
            arena,
            at: (from - start) as u64,
            len,
            fill: Some((filler, ticket)),
            cut: true,
            order,
        });
        self.filling.push(Fill { from, to, filler, ticket });
        QUEUED.store(true, Ordering::Release);
        Ok(data)
    }

    fn put_direct(
        &mut self,
        (start, from, to): (usize, usize, usize),
        made: &mut Option<Made>,
        own: &[(usize, usize)],
        later: &mut InPlace,
    ) -> Result<bool, Want> {
        if self.direct == 0 || later.full() {
            return Ok(false);
        }
        if !direct::unlocked() {
            self.send_kept(made, own)?;
        }
        if !direct::may(from - start, to - start) {
            return Ok(false);
        }
        let dst = (self.direct + (from - start)) as *mut u8;
        direct::wrote(from - start, to - start);
        later.push((from, dst, to - from));
        Ok(true)
    }
}

const LATER_MOST: usize = 8;

fn no_upload_memory() {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::warn!("the fed graphics heap: no upload memory; a range did not go up (said once)"));
}

fn mapped_fill(shadow: &Arc<Shadow>, start: usize, len: usize) -> Option<u64> {
    if Arc::strong_count(shadow) != 1 || Arc::weak_count(shadow) != 0 {
        return None;
    }
    let dst = shadow.fed_mapping()?;
    let version = {
        let feed = feed();
        if feed.heap.is_some() || direct::post_cut() {
            return None;
        }
        feed.before_fill
    };
    take(start, dst, len);
    std::sync::atomic::fence(Ordering::SeqCst);
    Some(version)
}

fn first_fill<E>(
    snapshot: Option<u64>,
    announcements: u64,
    post_cut: bool,
    queue: impl FnOnce() -> Result<(), E>,
) -> Result<bool, E> {
    if snapshot == Some(announcements) && !post_cut {
        return Ok(true);
    }
    queue()?;
    Ok(false)
}

fn stand(shadow: &Arc<Shadow>) -> bool {
    let (start, len) = shadow.span();
    let (start, end) = (start as usize, (start + len) as usize);
    let mut feed = feed();
    if feed.heap.is_some() {
        return false;
    }
    title_memory::stand();
    feed.heap = Some(Heap { start, end, shadow: shadow.clone() });
    let _ = FED.set(shadow.clone());
    RANGE[0].store(start as u64, Ordering::Release);
    RANGE[1].store(end as u64, Ordering::Release);
    drop(feed);
    tracing::info!(
        "the title's graphics heap {start:#x}+{len:#x}: the card reads it where the title writes it; nothing copied, its \
         announcements left aside (COROQ_GRAPHICS_HEAP_IN_PLACE)"
    );
    true
}

pub(crate) fn fill(shadow: &Arc<Shadow>) -> bool {
    if shadow.is_the_titles() {
        return stand(shadow);
    }
    let (start, len) = shadow.span();
    let (start, end) = (start as usize, (start + len) as usize);
    let version = mapped_fill(shadow, start, end - start);
    let where_written = fetched::opened(start, end - start);
    let mut made: Option<Made> = None;
    loop {
        let mut feed = feed();
        if feed.heap.is_some() {
            drop(feed);
            drop(made);
            return false;
        }
        let order = if lanes_on() { lanes::LANES.ticket() } else { 0 };
        let before_fill = feed.before_fill;
        let filled = match first_fill(version, before_fill, direct::post_cut(), || match where_written {
            Some(source) => {
                source.mark_whole();
                Ok(())
            }
            None => feed.queue((start, start, end), &mut made, order, Held::NONE),
        }) {
            Ok(filled) => filled,
            Err(want) => {
                drop(feed);
                drop(made.take());
                match want.make() {
                    Some(m) => {
                        made = Some(m);
                        continue;
                    }
                    None => {
                        no_upload_memory();
                        return false;
                    }
                }
            }
        };
        feed.heap = Some(Heap { start, end, shadow: shadow.clone() });
        let in_place = shadow.fed_mapping().inspect(|&mapped| {
            feed.direct = mapped as usize;
            direct::start(end - start, mapped as usize);
            if filled {
                direct::sent(std::iter::once((0, len)), 0);
                direct::wrote(0, end - start);
            }
        });
        let _ = FED.set(shadow.clone());
        RANGE[0].store(start as u64, Ordering::Release);
        RANGE[1].store(end as u64, Ordering::Release);
        drop(feed);
        drop(made);
        if in_place.is_some() {
            tracing::info!(
                first_fill_in_place = filled,
                "the title's graphics heap {start:#x}+{len:#x}: one buffer in card memory the CPU maps, fed from title \
                 memory at the title's announcements, written in place where no copy into the stripe is pending and no \
                 submission in flight saw it, else through the copy queue; the material constants and the record pool \
                 through the copy queue (COROQ_FED_HEAP_DIRECT)"
            );
        } else {
            if direct::wanted() {
                tracing::warn!(
                    "the title's graphics heap: asked in card memory the CPU maps (COROQ_FED_HEAP_DIRECT), which \
                     could not be had; fed through the copy queue on one lock"
                );
            }
            tracing::info!(
                "the title's graphics heap {start:#x}+{len:#x}: one buffer in the card's memory, fed from title memory at \
                 the title's announcements through the copy queue; nothing compared, nothing fetched back, no guards"
            );
        }
        return true;
    }
}

pub(crate) fn holding(start: u64, len: u64) -> Option<Arc<Shadow>> {
    holds(start, len).then(|| feed().heap.as_ref().map(|h| h.shadow.clone())).flatten()
}

pub(crate) fn span() -> std::ops::Range<u64> {
    let (from, to) = published();
    from as u64..to as u64
}

pub(crate) fn holds(at: u64, len: u64) -> bool {
    let end = RANGE[1].load(Ordering::Acquire);
    end != 0 && at >= RANGE[0].load(Ordering::Acquire) && at.saturating_add(len) <= end
}

fn published() -> (usize, usize) {
    let end = RANGE[1].load(Ordering::Acquire) as usize;
    (RANGE[0].load(Ordering::Acquire) as usize, end)
}

static FED: OnceLock<Arc<Shadow>> = OnceLock::new();

pub(crate) fn copy_holding(at: u64, len: u64) -> Option<&'static Arc<Shadow>> {
    if !holds(at, len) {
        return None;
    }
    FED.get()
}

pub(crate) fn read_from_the_card(at: u64, to: &mut [u8]) -> bool {
    let Some(mapped) = copy_holding(at, to.len() as u64).and_then(|copy| copy.fed_mapping()) else { return false };
    let from = mapped as usize + (at as usize - published().0);
    unsafe { frame_pages::read_card(from, to.as_mut_ptr(), to.len()) };
    true
}

pub(crate) fn is_at_rest(at: u64, len: usize) -> bool {
    let from = (at as usize).wrapping_sub(published().0);
    holds(at, len as u64) && direct::copies_landed(from, from + len)
}

pub(crate) fn copy_and_range() -> Option<(&'static Arc<Shadow>, (u64, u64))> {
    let (start, end) = published();
    if end == 0 {
        return None;
    }
    Some((FED.get()?, (start as u64, end as u64)))
}

pub(crate) fn card_buffer() -> Option<(ID3D12Resource, u64, u64)> {
    let feed = feed();
    let heap = feed.heap.as_ref()?;
    Some((heap.shadow.buffer.clone(), heap.start as u64, (heap.end - heap.start) as u64))
}

struct Outside<'a> {
    at: usize,
    to: usize,
    skip: std::slice::Iter<'a, (usize, usize)>,
}

impl<'a> Outside<'a> {
    fn new(from: usize, to: usize, skip: &'a [(usize, usize)]) -> Self {
        let first = skip.partition_point(|&(_, b)| b <= from);
        Outside { at: from, to, skip: skip[first..].iter() }
    }
}

impl Iterator for Outside<'_> {
    type Item = (usize, usize);

    fn next(&mut self) -> Option<(usize, usize)> {
        while self.at < self.to {
            match self.skip.next() {
                Some(&(a, b)) if a < self.to => {
                    let piece = (self.at, a);
                    self.at = self.at.max(b);
                    if piece.0 < piece.1 {
                        return Some(piece);
                    }
                }
                _ => {
                    let piece = (self.at, self.to);
                    self.at = self.to;
                    return Some(piece);
                }
            }
        }
        None
    }
}

pub fn written(address: usize, len: usize, event: Event) {
    if len == 0 || !on() {
        return;
    }
    if frame_pages::on_the_cards_side(address) {
        image_heaps::in_card::announced(address, len);
        return;
    }
    recorded::noted(address, len, event);
    let end = address.saturating_add(len);
    if published().1 != 0 && title_memory::stands() {
        return;
    }
    if !frame_pages::told((address, len), event, |from, to| told_of(from, to, event)) {
        told_of(address, end, event);
    }
}

fn told_of(address: usize, end: usize, event: Event) {
    let (start, stop) = published();
    if stop != 0 {
        if lasting::in_card::told((address, end), event, |from, to| announced((from, to), event, Held::NONE)) {
            return;
        }
        if address >= stop || end <= start {
            return;
        }
        if image_heaps::in_card::told((address, end), event, |from, to| told_of(from, to, event)) {
            return;
        }
        if lasting::sent((address, end - address), event, |from, to, held| announced((from, to), event, held)) {
            return;
        }
    }
    announced((address, end), event, Held::NONE);
}

fn announced((address, end): (usize, usize), event: Event, by: Held) {
    let len = end - address;
    let (start, stop) = published();
    let _census = super::census_paths::scope(super::census_paths::Caller::Announcement);
    if stop != 0 && by.none() && fetched::marked((address.max(start), end.min(stop)), event) {
        return;
    }
    let lanes = lanes_on();
    if lanes && stop != 0 && by.none() && lanes::written((start, address.max(start), end.min(stop)), event) {
        return;
    }
    let may_place = !matches!(event, Event::Material | Event::RecordPool);
    if may_place && stop != 0 && placed((start, address.max(start), end.min(stop)), event, by) {
        return;
    }
    let mut at = address;
    let mut made: Option<Made> = None;
    let mut refused = false;
    let filler = fill_out().then(|| FILLER.with(|f| *f));
    loop {
        let mut later: [(usize, *mut u8, usize); LATER_MOST] = [(0, std::ptr::null_mut(), 0); LATER_MOST];
        let mut laters = 0;
        let mut in_place = InPlace::new();
        let mut order = held_apart(at, end);
        let mut feed = feed_counted(crate::diag::lock_waits::Lock::FeedAnnounce);
        if order.is_none() && feed.direct != 0 && direct::unlocked() {
            continue;
        }
        let held = HeldTimer::start();
        if title_memory::stands() {
            return;
        }
        let Some(heap) = &feed.heap else {
            feed.before_fill = feed.before_fill.wrapping_add(1);
            drop(feed);
            drop(made);
            count(DROPPED, 1);
            count(DROPPED + 1, len as u64);
            return;
        };
        let (start, from, to) = (heap.start, at.max(heap.start), end.min(heap.end));
        let mut wanted: Option<(Want, usize)> = None;
        if from < to {
            let ticket = filler.map(|f| {
                feed.filling.retain(|g| g.filler.filling(g.ticket));
                feed.ticket += 1;
                f.ticket.store(feed.ticket, Ordering::Release);
                feed.ticket
            });
            let cards_own = std::mem::take(&mut feed.cards_own);
            let mut kept = 0;
            for (a, b) in Outside::new(from, to, &cards_own) {
                let placed = if may_place {
                    feed.put_direct((start, a, b), &mut made, &cards_own, &mut in_place)
                } else {
                    Ok(false)
                };
                let queued = match placed {
                    Err(want) => Err(want),
                    Ok(true) => Ok(()),
                    Ok(false) => {
                        let (small, first) = if lanes {
                            (false, Ok(()))
                        } else if by.none() {
                            feed.coalesce((start, a, b), &mut made, &cards_own)
                        } else {
                            (false, feed.send_kept(&mut made, &cards_own))
                        };
                        let order = if lanes { lanes::LANES.ticket() } else { 0 };
                        match (filler, ticket) {
                            _ if small || first.is_err() => first,
                            (Some(f), Some(t)) if laters < LATER_MOST && !meets_filling(&feed.filling, a, b) => {
                                feed.queue_later((start, a, b), &mut made, f, (t, order)).map(|data| {
                                    later[laters] = (a, data, b - a);
                                    laters += 1;
                                    fill_count(FILLED_OUT, 1);
                                })
                            }
                            (Some(_), Some(_)) => {
                                let met = feed
                                    .filling
                                    .iter()
                                    .filter(|g| g.from < b && a < g.to)
                                    .copied()
                                    .collect::<Vec<Fill>>();
                                if wait_every(&met) {
                                    fill_count(FILLED_MET, 1);
                                }
                                feed.queue((start, a, b), &mut made, order, by)
                            }
                            _ => feed.queue((start, a, b), &mut made, order, by),
                        }
                    }
                };
                match queued {
                    Ok(()) => {
                        kept += b - a;
                        count(2 * event as usize, 1);
                        count(2 * event as usize + 1, (b - a) as u64);
                    }
                    Err(want) => {
                        wanted = Some((want, a));
                        break;
                    }
                }
            }
            feed.cards_own = cards_own;
            let passed = wanted.as_ref().map_or(to, |w| w.1) - from;
            if kept < passed {
                lasting::in_doubt(from, to);
                if !refused {
                    count(REFUSED, 1);
                    refused = true;
                }
                count(REFUSED + 1, (passed - kept) as u64);
            }
        }
        let placing = (in_place.n > 0).then(|| {
            let pieces = in_place.writes().iter().map(|&(src, _, len)| (src - start, len));
            (order.take().unwrap_or_else(|| direct::write_order(pieces)), direct::writing(in_place.n))
        });
        drop(feed);
        drop(order);
        held.stop();
        if let Some((order, epoch)) = placing {
            for &(src, dst, len) in in_place.writes() {
                by.take(src, dst, len);
            }
            direct::written(epoch, in_place.n);
            drop(order);
        }
        if let Some(f) = filler {
            for &(src, data, len) in &later[..laters] {
                by.take(src, data, len);
            }
            if laters > 0 {
                std::sync::atomic::fence(Ordering::SeqCst);
            }
            f.done();
        }
        drop(made.take());
        let Some((want, a)) = wanted else { return };
        match want.make() {
            Some(m) => made = Some(m),
            None => {
                no_upload_memory();
                owe(a, end);
                return;
            }
        }
        at = a;
    }
}

fn owe(from: usize, to: usize) {
    let mut feed = feed();
    let Some((start, stop)) = feed.heap.as_ref().map(|heap| (heap.start, heap.end)) else { return };
    let (from, to) = (from.max(start), to.min(stop));
    if from >= to {
        return;
    }
    lasting::in_doubt(from, to);
    let (from, to) = (from - start, to - start);
    feed.owed.owe(std::iter::once((from as u64, to as u64)));
    if feed.direct != 0 {
        direct::queued(from, to);
    }
    QUEUED.store(true, Ordering::SeqCst);
}

fn placed((start, from, to): (usize, usize, usize), event: Event, by: Held) -> bool {
    direct::place(
        (from - start, to - start),
        event,
        || !card_written::PUBLISHED.may_hold(from as u64, (to - from) as u64),
        |dst| by.take(from, dst, to - from),
    )
}

fn held_apart(from: usize, to: usize) -> Option<direct::Order<'static>> {
    let (start, stop) = published();
    if stop == 0 {
        return None;
    }
    let (from, to) = (from.max(start), to.min(stop));
    if from < to { direct::hold(from - start, to - start) } else { Some(direct::Order::default()) }
}

pub(crate) fn layer_wrote(at: usize, len: usize) {
    let (start, end) = (RANGE[0].load(Ordering::Acquire) as usize, RANGE[1].load(Ordering::Acquire) as usize);
    if end != 0 && at < end && at.saturating_add(len) > start {
        written(at, len, Event::Layer);
    }
}

pub fn cards_own(ranges: &[(usize, usize)]) {
    let mut own: Vec<(usize, usize)> = ranges.iter().copied().filter(|&(a, b)| a < b).collect();
    own.sort_unstable();
    let mut joined: Vec<(usize, usize)> = Vec::with_capacity(own.len());
    for (a, b) in own {
        match joined.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => joined.push((a, b)),
        }
    }
    let lanes = lanes_on();
    recorded::owned(&joined);
    if lanes {
        lanes::LANES.own_begin(&joined);
    }
    joined.iter().for_each(|&(from, to)| lasting::in_doubt(from, to));
    let before = {
        let mut feed = feed();
        card_written::PUBLISHED.publish(&feed.cards_own, &joined);
        std::mem::replace(&mut feed.cards_own, joined)
    };
    before.iter().for_each(|&(from, to)| lasting::in_doubt(from, to));
    if lanes {
        lanes::LANES.own_end();
    }
}

pub(crate) fn card_may_have_written(at: u64, len: u64) -> bool {
    card_written::PUBLISHED.may_hold(at, len)
}

pub fn flipped() {
    #[cfg(feature = "diagnostics")]
    crate::diag::pass_recorder::flip();
}

pub(crate) fn line(frames: f64) {
    if lanes_on() {
        lanes::fold();
    }
    let mut c: [u64; 2 * EVENTS + 6] = std::array::from_fn(|i| COUNTS[i].swap(0, Ordering::Relaxed));
    let (placed, marked) = (direct::placed(), fetched::told());
    for (sum, n) in c.iter_mut().zip(placed.iter().zip(&marked).map(|(placed, marked)| placed + marked)) {
        *sum += n;
    }
    if !made() || title_memory::stands() {
        return;
    }
    let n = |v: u64| v as f64 / frames;
    let mb = |v: u64| v as f64 / 1e6 / frames;
    let e = |event: Event| (n(c[2 * event as usize]), mb(c[2 * event as usize + 1]));
    let [w, f, r, k, t, m, p, i, l] = [
        Event::WriteBack,
        Event::Flip,
        Event::TransientRelease,
        Event::TransientKick,
        Event::TransientRetired,
        Event::Material,
        Event::RecordPool,
        Event::InstanceLists,
        Event::Layer,
    ]
    .map(e);
    tracing::debug!(
        "the fed graphics heap per frame: copies queued (MB) at cache write-backs {:.1} ({:.2}), the frame heaps' flip \
         {:.1} ({:.2}), transient releases {:.1} ({:.2}), transient kicks {:.1} ({:.2}), retired transient pages still held at an \
         enqueue {:.1} ({:.2}), the material constants {:.1} \
         ({:.2}), the record pool {:.1} ({:.2}), views' instance lists {:.1} ({:.2}), writes of ours {:.1} ({:.2}); ranges refused in the card's own \
         memory {:.2} ({:.3} MB), dropped before \
         the card buffer was made {:.2} ({:.3} MB); reads of title memory that faulted {:.2}",
        w.0,
        w.1,
        f.0,
        f.1,
        r.0,
        r.1,
        k.0,
        k.1,
        t.0,
        t.1,
        m.0,
        m.1,
        p.0,
        p.1,
        i.0,
        i.1,
        l.0,
        l.1,
        n(c[REFUSED]),
        mb(c[REFUSED + 1]),
        n(c[DROPPED]),
        mb(c[DROPPED + 1]),
        n(c[FAULTED]),
    );
    #[cfg(feature = "diagnostics")]
    tracing::debug!(
        "the fed graphics heap per frame: the feed's lock held by announcements {:.0} microseconds",
        n(c[HELD_US]),
    );
    direct::line(frames, &placed);
    crate::host::gpu_upload::by_driver::line();
    frame_pages::line(frames);
    image_heaps::in_card::line(frames);
    lasting::line(frames);
    look_alikes::line();
    fetched::line(frames, &marked);
    lie_line(frames);
}

static LIE: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];
const LIE_NEAR: u64 = 64;
const LIE_CLOSE: u64 = 4096;

fn lie(queued: &[Queued]) {
    let mut order: Vec<&Queued> = queued.iter().collect();
    order.sort_unstable_by_key(|q| q.at);
    let mut counts = [0u64; 10];
    (counts[0], counts[1]) = (1, order.len() as u64);
    let mut reach: Option<&Queued> = None;
    for q in order {
        if let Some(r) = reach {
            let end = r.at + r.len;
            match q.at.checked_sub(end) {
                None => counts[2] += 1,
                Some(0) => {
                    counts[3] += 1;
                    counts[4] += u64::from(q.buffer == r.buffer && q.offset == r.offset + r.len);
                }
                Some(gap) if gap <= LIE_NEAR => (counts[5], counts[6]) = (counts[5] + 1, counts[6] + gap),
                Some(gap) if gap <= LIE_CLOSE => (counts[7], counts[8]) = (counts[7] + 1, counts[8] + gap),
                Some(_) => counts[9] += 1,
            }
            if q.at + q.len <= end {
                continue;
            }
        }
        reach = Some(q);
    }
    for (sum, n) in LIE.iter().zip(counts) {
        sum.fetch_add(n, Ordering::Relaxed);
    }
}

fn lie_line(frames: f64) {
    let c = LIE.each_ref().map(|c| c.swap(0, Ordering::Relaxed) as f64 / frames);
    if c[0] == 0.0 {
        return;
    }
    tracing::info!(
        "the fed graphics heap's copies by where they lie (COROQ_CARD_TIMES), per frame: {:.1} sends of {:.1} copies; \
         sorted by where they go in their send, each against the furthest byte those before it reach: {:.1} begin \
         before it, {:.1} at it ({:.1} of them with their upload pieces touching too), {:.1} within {LIE_NEAR} bytes \
         behind it ({:.0} bytes between), {:.1} within {LIE_CLOSE} ({:.1} KB between), {:.1} further; the first of \
         each send and those further make {:.1} blocks",
        c[0],
        c[1],
        c[2],
        c[3],
        c[4],
        c[5],
        c[6],
        c[7],
        c[8] / 1e3,
        c[9],
        c[0] + c[9],
    );
}

pub(crate) fn view_mapped(at: usize, len: usize, section: usize, offset: u64) {
    title_memory::view_mapped(at, len);
    fetched::view_mapped(at, len, section, offset);
}

pub(crate) fn queued() -> bool {
    QUEUED.load(Ordering::Acquire) || fetched::queued()
}

pub(crate) fn fetched_by_the_card() -> bool {
    fetched::by_the_card()
}

pub(crate) fn send(host: &crate::host::Host, number: u64) {
    let where_written = fetched::taken(number);
    let gathered = if lanes_on() { lanes::gather(number) } else { gather(number) };
    let Some((mut queued, buffer)) = gathered else {
        where_written.into_iter().for_each(fetched::Fetched::not_sent);
        return;
    };
    where_written.iter().for_each(fetched::Fetched::put_in_doubt);
    if queued.is_empty() && where_written.is_none() {
        room::give_gathered(queued);
        return;
    }
    let mut waited = 0;
    for q in &queued {
        if let Some((filler, ticket)) = q.fill {
            waited += u64::from(filler.wait(ticket));
        }
    }
    fill_count(SEND_WAITED, waited);
    if crate::diag::card_time::times() {
        lie(&queued);
    }
    if crate::host::copy_pieces() {
        let mut copies: Vec<CopyLent<'_>> = room::copies();
        copies.extend(queued.iter().map(|q| CopyLent {
            class: CopyClass::Heap,
            to: &buffer,
            from: &q.buffer,
            offset: q.offset,
            at: q.at,
            len: q.len,
        }));
        copies.extend(where_written.iter().flat_map(|fetched| fetched.copies(&buffer)));
        host.copy_send_lent(number, &copies);
        room::give_copies(copies);
        where_written.into_iter().for_each(|fetched| fetched.sent(host));
    } else {
        let copies: Vec<CopyUp> = queued
            .iter()
            .map(|q| CopyUp {
                class: CopyClass::Heap,
                to: buffer.clone(),
                from: q.buffer.clone(),
                offset: q.offset,
                at: q.at,
                len: q.len,
            })
            .collect();
        host.copy_send(number, &copies);
    }
    for q in queued.drain(..) {
        if q.arena.is_none() && q.cut {
            crate::host::retire(q.buffer);
        }
    }
    room::give_gathered(queued);
}

fn gather(number: u64) -> Option<(Vec<Queued>, ID3D12Resource)> {
    let mut made: Option<Made> = None;
    let spare = room::gathered();
    let mut in_place = None;
    let gathered = {
        let mut feed = coalesce::locked_for_send(&mut made);
        QUEUED.store(!feed.owed.is_empty(), Ordering::Release);
        let queued = std::mem::replace(&mut feed.queued, spare);
        for q in queued.iter().filter(|q| q.cut) {
            feed.staging.taken(q.arena, number);
        }
        if feed.direct != 0 {
            direct::sent(queued.iter().map(|q| (q.at, q.len)), number);
            for &(from, to) in feed.owed.ranges() {
                direct::queued(from, to);
            }
            in_place = Some(direct::take_locked());
        }
        feed.heap.as_ref().map(|heap| (queued, heap.shadow.buffer.clone()))
    };
    if let Some(epoch) = in_place {
        direct::wait_written(epoch);
    }
    drop(made);
    gathered
}
