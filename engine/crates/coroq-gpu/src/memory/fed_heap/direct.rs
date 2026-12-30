use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicU64, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release, Ordering::SeqCst,
};

use self::units::{Held, Units};
use super::{EVENTS, Event, image_heaps, shut};
use crate::diag::lock_waits::{self, Lock};
use crate::diag::turns::Turns;
use crate::platform::processors;

mod units;

const SPAN: usize = 64 << 10;

const COPY_SPAN: usize = 4 << 10;
const _: () = assert!(COPY_SPAN <= SPAN && SPAN.is_multiple_of(COPY_SPAN));
const _: () = assert!(super::kept::HOLE_MOST < COPY_SPAN as u64);

fn copy_span() -> usize {
    static SIZE: OnceLock<usize> = OnceLock::new();
    *SIZE.get_or_init(|| {
        let fine = std::env::var("COROQ_FED_HEAP_COPY_PAGES")
            .map_or(true, |v| !["0", "off", "false", "no"].iter().any(|s| v.trim().eq_ignore_ascii_case(s)));
        tracing::info!(
            fine,
            "the fed graphics heap: a queued copy keeps writes in place out of its own 4 KB pages only, the guess of what a \
             submission in flight reads stays 64 KB (COROQ_FED_HEAP_COPY_PAGES=0: 64 KB for both)"
        );
        if fine { COPY_SPAN } else { SPAN }
    })
}

pub(super) fn wanted() -> bool {
    crate::host::gpu_upload::fed_heap_direct()
}

const PENDING: u64 = u64::MAX;

pub(super) fn may_write(copy: u64, direct: u64, finished: u64, cut: u64) -> bool {
    let copy_landed = copy <= finished;
    let seen_in_flight = direct > finished && direct <= cut;
    copy_landed && !seen_in_flight
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    InPlace,
    CopyPending,
    InFlight,
}

#[repr(align(64))]
struct Stripe(std::sync::Mutex<()>);

struct Marks {
    copy: Box<[AtomicU64]>,
    direct: Box<[AtomicU64]>,
    page: usize,
    order: Box<[Stripe]>,
    units: Units,
    keeps: fn() -> Keeps,
    map: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keeps {
    Stripes,
    Units,
    Both,
}

#[derive(Default)]
pub(super) struct Order<'a> {
    _units: Option<Held<'a>>,
    _stripes: smallvec::SmallVec<[std::sync::MutexGuard<'a, ()>; 4]>,
}

fn stripes_of(from: usize, to: usize) -> std::ops::RangeInclusive<usize> {
    spans_of(from, to, SPAN)
}

fn spans_of(from: usize, to: usize, span: usize) -> std::ops::RangeInclusive<usize> {
    from / span..=(to - 1) / span
}

impl Marks {
    fn new(heap_len: usize, map: usize) -> Marks {
        Marks::with_page(heap_len, map, copy_span())
    }

    fn with_page(heap_len: usize, map: usize, page: usize) -> Marks {
        Marks {
            copy: (0..heap_len.div_ceil(page)).map(|_| AtomicU64::new(PENDING)).collect(),
            direct: (0..heap_len.div_ceil(SPAN)).map(|_| AtomicU64::new(0)).collect(),
            page,
            order: (0..heap_len.div_ceil(SPAN)).map(|_| Stripe(std::sync::Mutex::new(()))).collect(),
            units: Units::new(heap_len),
            keeps,
            map,
        }
    }

    fn hold(&self, from: usize, to: usize) -> Order<'_> {
        let keeps = (self.keeps)();
        let units = (keeps != Keeps::Stripes).then(|| self.units.hold(from, to));
        let stripes = stripes_of(from, to).map_while(|s| self.order.get(s)).filter(|_| keeps != Keeps::Units);
        Order { _units: units, _stripes: stripes.map(|s| lock_waits::lock(Lock::FeedAnnounce, &s.0)).collect() }
    }

    fn place(
        &self,
        lane: &Lane,
        clock: &Clock<'_>,
        finished: impl FnOnce() -> u64,
        (from, to): (usize, usize),
        free: impl FnOnce() -> bool,
        write: impl FnOnce(*mut u8),
    ) -> bool {
        let _order = self.hold(from, to);
        let _writing = lane.enter(clock.epoch);
        let Some(cut) = clock.last_cut() else { return false };
        if !free() || self.check(from, to, finished(), clock.before.unwrap_or(cut)) != Verdict::InPlace {
            return false;
        }
        self.wrote(from, to, cut);
        write((self.map + from) as *mut u8);
        true
    }

    fn check(&self, from: usize, to: usize, finished: u64, cut: u64) -> Verdict {
        for s in spans_of(from, to, self.page) {
            let Some(c) = self.copy.get(s) else { return Verdict::CopyPending };
            if c.load(Relaxed) > finished {
                return Verdict::CopyPending;
            }
        }
        if shut::shut(from, to, finished) {
            return Verdict::CopyPending;
        }
        for s in stripes_of(from, to) {
            let Some(d) = self.direct.get(s) else { return Verdict::CopyPending };
            if !may_write(0, d.load(Relaxed), finished, cut) {
                return Verdict::InFlight;
            }
        }
        Verdict::InPlace
    }

    fn copies_landed(&self, from: usize, to: usize, finished: u64) -> bool {
        spans_of(from, to, self.page).all(|s| self.copy.get(s).is_some_and(|c| c.load(Relaxed) <= finished))
    }

    fn wrote(&self, from: usize, to: usize, cut: u64) {
        for s in stripes_of(from, to) {
            if let Some(d) = self.direct.get(s)
                && d.load(Relaxed) <= cut
            {
                d.fetch_max(cut + 1, Relaxed);
            }
        }
    }

    fn queued(&self, from: usize, to: usize) {
        for s in spans_of(from, to, self.page) {
            if let Some(c) = self.copy.get(s) {
                c.store(PENDING, Relaxed);
            }
        }
    }

    fn sent(&self, ranges: impl Iterator<Item = (u64, u64)>, number: u64) {
        for (at, len) in ranges.filter(|&(_, len)| len > 0) {
            for s in spans_of(at as usize, (at + len) as usize, self.page) {
                if let Some(c) = self.copy.get(s) {
                    c.store(number, Relaxed);
                }
            }
        }
    }
}

static MARKS: OnceLock<Marks> = OnceLock::new();

static CUT: AtomicU64 = AtomicU64::new(0);

static EXECUTED: AtomicU64 = AtomicU64::new(0);

static WRITE_ORDER: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn stripes_apart() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FED_HEAP_STRIPES")
            .map_or(true, |v| !["0", "off", "false", "no"].iter().any(|s| v.trim().eq_ignore_ascii_case(s)));
        tracing::info!(
            on,
            "the fed graphics heap's writes in place wait only for earlier ones into the same 64 KB (COROQ_FED_HEAP_STRIPES=0: \
             each for every earlier one)"
        );
        on
    })
}

fn stripes_met(pieces: impl Iterator<Item = (usize, usize)>, stripes: usize) -> smallvec::SmallVec<[usize; 8]> {
    let mut met = smallvec::SmallVec::<[usize; 8]>::new();
    for (offset, len) in pieces.filter(|&(_, len)| len > 0) {
        for s in stripes_of(offset, offset + len) {
            if s < stripes {
                met.push(s);
            }
        }
    }
    met.sort_unstable();
    met.dedup();
    met
}

pub(super) fn unlocked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = std::env::var("COROQ_FED_HEAP_UNLOCKED")
            .map_or(true, |v| !["0", "off", "false", "no"].iter().any(|s| v.trim().eq_ignore_ascii_case(s)));
        let on = asked && stripes_apart();
        tracing::info!(
            on,
            "the fed graphics heap's writes in place are decided under the locks of their own 64 KB, the feed's lock is \
             left to the ranges that are queued (COROQ_FED_HEAP_UNLOCKED=0: every range under the feed's lock)"
        );
        on
    })
}

const APART_FROM: usize = 12;

fn apart(asked: &str, fast: usize) -> bool {
    match asked.trim() {
        "" => fast >= APART_FROM,
        asked => ["1", "on", "true", "yes"].iter().any(|s| asked.eq_ignore_ascii_case(s)),
    }
}

fn keeps() -> Keeps {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of("COROQ_FED_HEAP_BYTES_APART");
    let on = *ON.get_or_init(|| {
        let fast = processors::fast();
        let on = apart(&std::env::var("COROQ_FED_HEAP_BYTES_APART").unwrap_or_default(), fast);
        tracing::info!(
            on,
            fast,
            "the fed graphics heap's writes in place wait only for writes of the same 128 bytes, not of the same 64 KB, \
             where the fast cores have {APART_FROM} logical processors or more (COROQ_FED_HEAP_BYTES_APART=0: of the same \
             64 KB, 1: of the same 128 bytes, on every processor)"
        );
        on
    });
    match (on, on && TURNS.on()) {
        (false, _) => Keeps::Stripes,
        (true, true) => Keeps::Units,
        (true, false) => Keeps::Both,
    }
}

static EPOCH: AtomicU64 = AtomicU64::new(0);
static WRITING: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

struct Clock<'a> {
    cut: &'a AtomicU64,
    executed: &'a AtomicU64,
    epoch: &'a AtomicU64,
    before: Option<u64>,
}

impl Clock<'_> {
    fn last_cut(&self) -> Option<u64> {
        if self.before.is_some() { Some(self.cut.load(Acquire)) } else { sent_cut(self.cut, self.executed) }
    }
}

static CLOCK: Clock<'static> = Clock { cut: &CUT, executed: &EXECUTED, epoch: &EPOCH, before: None };

fn clock_for(from: usize, to: usize) -> Clock<'static> {
    Clock { before: image_heaps::cut_before(from, to), ..CLOCK }
}

const LANES: usize = 16;

#[repr(align(128))]
struct Lane {
    writing: [AtomicU64; 2],
    placed: [AtomicU64; 2 * EVENTS],
}

static WRITERS: [Lane; LANES] = [const { Lane::new() }; LANES];

struct Writing<'a>(&'a AtomicU64);

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        landed(self.0, 1);
    }
}

impl Lane {
    const fn new() -> Lane {
        Lane {
            writing: [const { AtomicU64::new(0) }; 2],
            placed: [const { AtomicU64::new(0) }; 2 * EVENTS],
        }
    }

    fn mine() -> &'static Lane {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        thread_local! {
            static MINE: &'static Lane = &WRITERS[NEXT.fetch_add(1, Relaxed) % LANES];
        }
        MINE.with(|lane| *lane)
    }

    fn enter(&self, epoch: &AtomicU64) -> Writing<'_> {
        loop {
            if let Some(entered) = self.enter_as(epoch, epoch.load(SeqCst)) {
                return entered;
            }
        }
    }

    fn enter_as(&self, epoch: &AtomicU64, now: u64) -> Option<Writing<'_>> {
        let writing = &self.writing[(now & 1) as usize];
        writing.fetch_add(1, SeqCst);
        let entered = Writing(writing);
        (epoch.load(SeqCst) == now).then_some(entered)
    }

    fn count(&self, event: Event, bytes: usize) {
        self.placed[2 * event as usize].fetch_add(1, Relaxed);
        self.placed[2 * event as usize + 1].fetch_add(bytes as u64, Relaxed);
    }
}

pub(super) fn place(
    (from, to): (usize, usize),
    event: Event,
    free: impl FnOnce() -> bool,
    write: impl FnOnce(*mut u8),
) -> bool {
    let Some(m) = MARKS.get().filter(|_| unlocked()) else { return false };
    let lane = Lane::mine();
    let placed = m.place(lane, &clock_for(from, to), crate::host::finished, (from, to), free, write);
    if placed {
        lane.count(event, to - from);
    }
    placed
}

pub(super) fn hold(from: usize, to: usize) -> Option<Order<'static>> {
    MARKS.get().filter(|_| unlocked()).map(|m| m.hold(from, to))
}

pub(super) fn placed() -> [u64; 2 * EVENTS] {
    std::array::from_fn(|i| WRITERS.iter().map(|lane| lane.placed[i].swap(0, Relaxed)).sum())
}

static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

pub(super) fn in_use() -> bool {
    MARKS.get().is_some()
}

pub(super) fn start(heap_len: usize, map: usize) {
    let _ = MARKS.set(Marks::new(heap_len, map));
}

fn sent_cut(cut: &AtomicU64, executed: &AtomicU64) -> Option<u64> {
    let cut = cut.load(Acquire);
    (executed.load(Acquire) == cut).then_some(cut)
}

pub(super) fn last_cut() -> u64 {
    CUT.load(Acquire)
}

pub(super) fn cut_if_sent() -> Option<u64> {
    sent_cut(&CUT, &EXECUTED)
}

pub(super) fn post_cut() -> bool {
    cut_if_sent().is_none()
}

pub(super) fn may(from: usize, to: usize) -> bool {
    let Some(m) = MARKS.get() else { return false };
    let clock = clock_for(from, to);
    let Some(cut) = clock.last_cut() else {
        COUNTS[6].fetch_add(1, Relaxed);
        COUNTS[7].fetch_add((to - from) as u64, Relaxed);
        return false;
    };
    let verdict = m.check(from, to, crate::host::finished(), clock.before.unwrap_or(cut));
    let bytes = (to - from) as u64;
    match verdict {
        Verdict::InPlace => {}
        Verdict::CopyPending => {
            shut::may_keep_out(from, to);
            COUNTS[2].fetch_add(1, Relaxed);
            COUNTS[3].fetch_add(bytes, Relaxed);
        }
        Verdict::InFlight => {
            COUNTS[4].fetch_add(1, Relaxed);
            COUNTS[5].fetch_add(bytes, Relaxed);
        }
    }
    verdict == Verdict::InPlace
}

pub(super) fn copies_landed(from: usize, to: usize) -> bool {
    !super::fetched::waiting(from, to)
        && !shut::shut(from, to, crate::host::finished())
        && MARKS.get().is_some_and(|m| m.copies_landed(from, to, crate::host::finished()))
}

pub(super) fn wrote(from: usize, to: usize) {
    COUNTS[0].fetch_add(1, Relaxed);
    COUNTS[1].fetch_add((to - from) as u64, Relaxed);
    if let Some(m) = MARKS.get() {
        m.wrote(from, to, CUT.load(Relaxed));
    }
}

pub(super) fn queued(from: usize, to: usize) {
    if let Some(m) = MARKS.get() {
        m.queued(from, to);
    }
}

pub(super) fn sent(ranges: impl Iterator<Item = (u64, u64)>, number: u64) {
    if let Some(m) = MARKS.get() {
        m.sent(ranges, number);
    }
}

pub(super) fn writing(n: usize) -> u64 {
    let epoch = EPOCH.load(Relaxed);
    WRITING[(epoch & 1) as usize].fetch_add(n as u64, Release);
    epoch
}

static WAITING: AtomicU64 = AtomicU64::new(0);

fn waits_by_address() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FED_HEAP_WAKE").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            on,
            "the fed graphics heap: a submission's cut waiting for writes in place still landing sleeps until the last one \
             wakes it (COROQ_FED_HEAP_WAKE=0: it yields, then sleeps 1 ms at a time)"
        );
        on
    })
}

pub(super) fn written(epoch: u64, n: usize) {
    landed(&WRITING[(epoch & 1) as usize], n as u64);
}

fn landed(writing: &AtomicU64, n: u64) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::x86_64::_mm_sfence()
    };
    #[cfg(not(target_arch = "x86_64"))]
    std::sync::atomic::fence(SeqCst);
    if writing.fetch_sub(n, SeqCst) == n && WAITING.load(SeqCst) != 0 {
        wake(writing);
    }
}

#[cfg(windows)]
fn wake(at: &AtomicU64) {
    unsafe { windows_sys::Win32::System::Threading::WakeByAddressAll(at.as_ptr().cast()) }
}

#[cfg(not(windows))]
fn wake(_at: &AtomicU64) {}

#[cfg(windows)]
fn sleep_on(at: &AtomicU64, value: u64) {
    unsafe {
        windows_sys::Win32::System::Threading::WaitOnAddress(
            at.as_ptr().cast(),
            (&raw const value).cast(),
            size_of::<u64>(),
            1,
        );
    }
}

#[cfg(not(windows))]
fn sleep_on(_at: &AtomicU64, _value: u64) {
    std::thread::sleep(std::time::Duration::from_millis(1));
}

pub(super) fn cut_locked(number: u64) -> u64 {
    CUT.fetch_max(number, Release);
    EPOCH.fetch_add(1, SeqCst)
}

pub(super) fn take_locked() -> u64 {
    EPOCH.fetch_add(1, SeqCst)
}

pub(super) fn executed(number: u64) {
    EXECUTED.fetch_max(number, Release);
}

pub(super) fn write_order(pieces: impl Iterator<Item = (usize, usize)>) -> Order<'static> {
    let Some(m) = MARKS.get().filter(|_| stripes_apart()) else {
        let all = smallvec::smallvec![WRITE_ORDER.lock().unwrap_or_else(|e| e.into_inner())];
        return Order { _units: None, _stripes: all };
    };
    let met = stripes_met(pieces, m.order.len()).into_iter();
    Order { _units: None, _stripes: met.map(|s| m.order[s].0.lock().unwrap_or_else(|e| e.into_inner())).collect() }
}

pub(super) fn wait_written(epoch: u64) {
    let parity = (epoch & 1) as usize;
    wait_landed(&WRITING[parity]);
    for lane in &WRITERS {
        wait_landed(&lane.writing[parity]);
    }
}

fn wait_landed(writing: &AtomicU64) {
    for _ in 0..2_000 {
        if writing.load(SeqCst) == 0 {
            return;
        }
        std::hint::spin_loop();
    }
    if waits_by_address() {
        WAITING.fetch_add(1, SeqCst);
        loop {
            let now = writing.load(SeqCst);
            if now == 0 {
                break;
            }
            sleep_on(writing, now);
        }
        WAITING.fetch_sub(1, SeqCst);
        return;
    }
    let mut yields = 0u32;
    while writing.load(Acquire) != 0 {
        if yields < 256 {
            yields += 1;
            std::thread::yield_now();
        } else {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

pub(super) fn line(frames: f64, placed: &[u64; 2 * EVENTS]) {
    let mut c: [u64; 8] = std::array::from_fn(|i| COUNTS[i].swap(0, Relaxed));
    if MARKS.get().is_none() {
        return;
    }
    for event in placed.chunks_exact(2) {
        c[0] += event[0];
        c[1] += event[1];
    }
    let all = c[0] + c[2] + c[4] + c[6];
    tracing::info!(
        "the fed graphics heap written in place (COROQ_FED_HEAP_DIRECT) per frame: {:.0} ranges ({:.2} MB); \
         queued instead, a copy into the stripe still pending {:.1} ({:.3} MB), \
         the stripe seen by a submission in flight {:.1} ({:.3} MB), \
         a submission cut and not sent yet {:.1} ({:.3} MB); {:.2} % in place",
        c[0] as f64 / frames,
        c[1] as f64 / 1e6 / frames,
        c[2] as f64 / frames,
        c[3] as f64 / 1e6 / frames,
        c[4] as f64 / frames,
        c[5] as f64 / 1e6 / frames,
        c[6] as f64 / frames,
        c[7] as f64 / 1e6 / frames,
        if all == 0 { 0.0 } else { 100.0 * c[0] as f64 / all as f64 },
    );
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

    use super::{Clock, Keeps, Lane, Marks, PENDING, SPAN, Verdict, apart, may_write, sent_cut};
    use crate::host::gpu_upload::{Card, Setting, decide_fed_heap_direct};

    #[test]
    fn the_writes_wait_for_the_same_bytes_only_where_the_fast_cores_have_twelve_processors() {
        assert_eq!([4, 8, 11, 12, 16, 24, 32].map(|fast| apart(" ", fast)), [false, false, false, true, true, true, true]);
        for fast in [4, 32] {
            assert_eq!(["1", " on ", "TRUE", "yes"].map(|asked| apart(asked, fast)), [true; 4]);
            assert_eq!(["0", "off", "false", "no", "2"].map(|asked| apart(asked, fast)), [false; 5]);
        }
    }

    #[test]
    fn a_pending_copy_keeps_the_stripe_queued() {
        assert!(!may_write(10, 0, 9, 9));
        assert!(!may_write(10, 0, 9, 12));
        assert!(may_write(10, 0, 10, 12));
        assert!(!may_write(PENDING, 0, u64::MAX - 1, u64::MAX - 1));
    }

    #[test]
    fn a_submission_in_flight_that_sees_the_stripe_keeps_it_queued() {
        assert!(!may_write(0, 7, 6, 7));
        assert!(may_write(0, 7, 6, 6));
        assert!(may_write(0, 7, 7, 9));
    }

    #[test]
    fn a_cut_counts_only_while_its_own_submission_is_the_last_one_sent() {
        let sent = |cut, executed| sent_cut(&AtomicU64::new(cut), &AtomicU64::new(executed));
        assert_eq!(sent(4, 4), Some(4));
        assert_eq!(sent(5, 4), None, "cut and not sent yet");
        assert_eq!(sent(4, 5), None, "another submission was cut and sent since the cut was read");
    }

    #[test]
    fn untouched_stripes_are_written_in_place() {
        assert!(may_write(0, 0, 0, 0));
        assert!(may_write(3, 2, 5, 8));
    }

    #[test]
    fn a_copy_not_cut_yet_holds_past_finished_submissions() {
        let m = Marks::new(4 * SPAN, 0);
        m.sent([(0, 4 * SPAN as u64)].into_iter(), 10);
        m.queued(SPAN + 5, SPAN + 9);
        assert_eq!(m.check(SPAN, SPAN + 16, 11, 11), Verdict::CopyPending);
        assert_eq!(m.check(0, 16, 11, 11), Verdict::InPlace);
        m.sent([((SPAN + 5) as u64, 4)].into_iter(), 12);
        assert_eq!(m.check(SPAN, SPAN + 16, 11, 12), Verdict::CopyPending);
        assert_eq!(m.check(SPAN, SPAN + 16, 12, 12), Verdict::InPlace);
        assert_eq!(m.check(SPAN - 4, SPAN + 4, 11, 12), Verdict::CopyPending);
    }

    #[test]
    fn the_first_fill_holds_every_stripe_until_it_has_run() {
        let m = Marks::new(3 * SPAN + 1, 0);
        assert_eq!(m.check(0, 1, 50, 50), Verdict::CopyPending);
        assert_eq!(m.check(3 * SPAN, 3 * SPAN + 1, 50, 50), Verdict::CopyPending);
        m.sent([(0, (3 * SPAN + 1) as u64)].into_iter(), 51);
        assert_eq!(m.check(0, 3 * SPAN + 1, 50, 51), Verdict::CopyPending);
        assert_eq!(m.check(0, 3 * SPAN + 1, 51, 51), Verdict::InPlace);
        assert_eq!(m.check(4 * SPAN, 4 * SPAN + 1, 51, 51), Verdict::CopyPending);
    }

    #[test]
    fn a_write_in_place_holds_its_stripe_while_its_first_viewer_runs() {
        let m = Marks::new(2 * SPAN, 0);
        m.sent([(0, 2 * SPAN as u64)].into_iter(), 1);
        m.wrote(10, 20, 7);
        assert_eq!(m.check(0, 30, 7, 7), Verdict::InPlace);
        assert_eq!(m.check(0, 30, 7, 8), Verdict::InFlight);
        assert_eq!(m.check(SPAN, SPAN + 30, 7, 8), Verdict::InPlace);
        assert_eq!(m.check(0, 30, 8, 9), Verdict::InPlace);
        m.wrote(10, 20, 9);
        m.queued(0, 4);
        assert_eq!(m.check(0, 30, 9, 10), Verdict::CopyPending);
    }

    #[test]
    fn a_pending_copy_holds_only_its_own_pages() {
        use super::{COPY_SPAN, Marks};
        let m = Marks::with_page(2 * SPAN, 0, COPY_SPAN);
        m.sent([(0, 2 * SPAN as u64)].into_iter(), 1);
        m.queued(100, 300);
        assert_eq!(m.check(0, 64, 1, 1), Verdict::CopyPending);
        assert_eq!(m.check(COPY_SPAN, COPY_SPAN + 64, 1, 1), Verdict::InPlace);
        assert_eq!(m.check(COPY_SPAN - 8, COPY_SPAN + 8, 1, 1), Verdict::CopyPending);
        m.sent([(100, 200)].into_iter(), 2);
        assert_eq!(m.check(0, 64, 1, 2), Verdict::CopyPending);
        assert_eq!(m.check(0, 64, 2, 2), Verdict::InPlace);
        m.wrote(COPY_SPAN, COPY_SPAN + 8, 2);
        assert_eq!(m.check(3 * COPY_SPAN, 3 * COPY_SPAN + 8, 2, 3), Verdict::InFlight);
        let coarse = Marks::with_page(2 * SPAN, 0, SPAN);
        coarse.sent([(0, 2 * SPAN as u64)].into_iter(), 1);
        coarse.queued(100, 300);
        assert_eq!(coarse.check(COPY_SPAN, COPY_SPAN + 64, 1, 1), Verdict::CopyPending);
    }

    #[test]
    fn a_page_still_owed_a_copy_stays_pending_behind_another_copy_into_it() {
        use super::COPY_SPAN;
        let m = Marks::with_page(2 * SPAN, 0, COPY_SPAN);
        m.sent([(0, 2 * SPAN as u64)].into_iter(), 1);
        m.sent([(0, 64), (COPY_SPAN as u64, 64)].into_iter(), 2);
        m.queued(100, 200);
        assert_eq!(m.check(0, 64, 2, 2), Verdict::CopyPending);
        assert_eq!(m.check(COPY_SPAN, COPY_SPAN + 64, 2, 2), Verdict::InPlace);
        m.sent([(100, 100)].into_iter(), 3);
        assert_eq!(m.check(0, 64, 2, 3), Verdict::CopyPending);
        assert_eq!(m.check(0, 64, 3, 3), Verdict::InPlace);
    }

    #[test]
    fn writes_in_place_order_by_the_stripes_they_meet() {
        use super::stripes_met;
        let met = |pieces: &[(usize, usize)]| stripes_met(pieces.iter().copied(), 4).into_vec();
        assert_eq!(met(&[(10, 20)]), [0]);
        assert_eq!(met(&[(SPAN - 4, 8)]), [0, 1]);
        assert_eq!(met(&[(3 * SPAN + 1, 4), (16, 4), (SPAN - 1, 1)]), [0, 3]);
        assert_eq!(met(&[(2 * SPAN, 0)]), Vec::<usize>::new());
        assert_eq!(met(&[(4 * SPAN, 8)]), Vec::<usize>::new());
    }

    fn idle(stripes: usize, map: usize) -> Marks {
        let m = Marks::new(stripes * SPAN, map);
        m.sent([(0, (stripes * SPAN) as u64)].into_iter(), 0);
        m
    }

    fn turning() -> Keeps {
        static ASKED: AtomicU64 = AtomicU64::new(0);
        if ASKED.fetch_add(1, SeqCst) / 40 % 2 == 0 { Keeps::Units } else { Keeps::Both }
    }

    const WAYS: [fn() -> Keeps; 3] = [|| Keeps::Stripes, || Keeps::Units, turning];

    #[derive(Default)]
    struct Numbers {
        cut: AtomicU64,
        executed: AtomicU64,
        epoch: AtomicU64,
        finished: AtomicU64,
    }

    impl Numbers {
        fn clock(&self) -> Clock<'_> {
            Clock { cut: &self.cut, executed: &self.executed, epoch: &self.epoch, before: None }
        }
    }

    #[test]
    fn a_writer_held_up_across_a_cut_enters_the_epoch_behind_it() {
        let (lane, epoch) = (Lane::new(), AtomicU64::new(4));
        let counted = || lane.writing.each_ref().map(|w| w.load(SeqCst));
        let before = epoch.load(SeqCst);
        epoch.fetch_add(1, SeqCst);
        assert!(lane.enter_as(&epoch, before).is_none());
        assert_eq!(counted(), [0, 0]);
        let writing = lane.enter(&epoch);
        assert_eq!(counted(), [0, 1]);
        drop(writing);
        assert_eq!(counted(), [0, 0]);
    }

    #[test]
    fn a_range_over_two_stripes_is_placed_whole_or_not_at_all() {
        let (m, lane, n) = (idle(3, 0x1000), Lane::new(), Numbers::default());
        let range = (SPAN - 8, SPAN + 8);
        let first_viewers = || [0, 1, 2].map(|s: usize| m.direct[s].load(SeqCst));
        let at = |finished: u64, free: bool| {
            let mut at = None;
            let placed = m.place(&lane, &n.clock(), || finished, range, || free, |dst| at = Some(dst as usize));
            assert_eq!(placed, at.is_some());
            at
        };
        m.queued(SPAN + 64, SPAN + 72);
        assert_eq!(at(0, true), None, "a copy into the second stripe's page waits");
        m.sent([((SPAN + 64) as u64, 8)].into_iter(), 1);
        n.cut.store(1, SeqCst);
        assert_eq!(at(0, true), None, "submission 1 is cut and not handed over");
        n.executed.store(1, SeqCst);
        assert_eq!(at(0, true), None, "the copy has not run");
        assert_eq!(at(1, false), None, "the card's own range");
        assert_eq!(first_viewers(), [0, 0, 0]);
        assert_eq!(at(1, true), Some(0x1000 + SPAN - 8));
        assert_eq!(first_viewers(), [2, 2, 0]);
        n.cut.store(2, SeqCst);
        n.executed.store(2, SeqCst);
        assert_eq!(at(1, true), None, "submission 2 is the first to see it");
        assert_eq!(at(2, true), Some(0x1000 + SPAN - 8));
        assert_eq!(lane.writing.each_ref().map(|w| w.load(SeqCst)), [0, 0]);
    }

    #[test]
    fn what_fills_a_piece_waits_only_for_what_was_cut_before_it_was_taken() {
        let (m, lane, n) = (idle(2, 0x1000), Lane::new(), Numbers::default());
        let placed = |before: Option<u64>, finished: u64, at: usize| {
            let clock = Clock { before, ..n.clock() };
            m.place(&lane, &clock, || finished, (at, at + 92), || true, |_| ())
        };
        let numbers = |cut: u64, executed: u64| {
            n.cut.store(cut, SeqCst);
            n.executed.store(executed, SeqCst);
        };
        assert!(placed(None, 0, 0));
        numbers(1, 1);
        assert!(!placed(Some(1), 0, 96), "submission 1 reads what stood there before the piece was taken");
        numbers(2, 1);
        assert!(!placed(None, 1, 96), "submission 2 is cut and not sent yet");
        assert!(placed(Some(1), 1, 96));
        assert_eq!(m.direct[0].load(SeqCst), 3, "the next submission is the first to see it");
        numbers(3, 3);
        assert!(!placed(None, 1, 192), "submission 3 runs");
        assert!(placed(Some(1), 1, 192));
        m.queued(4096, 4100);
        m.sent([(4096, 4)].into_iter(), 4);
        numbers(4, 4);
        assert!(!placed(Some(1), 3, 4200), "a copy into the same page has not run");
        assert!(placed(Some(1), 4, 4200));
        numbers(5, 5);
        assert!(!placed(Some(5), 4, 192), "taken again, with submission 5 still running");
        assert!(placed(Some(5), 5, 192));
    }

    #[test]
    fn writers_of_other_stripes_do_not_wait_and_a_cut_waits_for_the_bytes() {
        WAYS.into_iter().for_each(others_go_on_and_a_cut_waits);
    }

    fn others_go_on_and_a_cut_waits(keeps: fn() -> Keeps) {
        use std::sync::mpsc::channel;
        use std::time::Duration;
        let (m, n) = (Marks { keeps, ..idle(2, 0) }, Numbers::default());
        let lanes: [Lane; 2] = std::array::from_fn(|_| Lane::new());
        let (long, short) = (Duration::from_secs(20), Duration::from_millis(30));
        let place = |lane: usize, stripe: usize, write: &dyn Fn()| {
            m.place(&lanes[lane], &n.clock(), || 0, (stripe * SPAN, stripe * SPAN + 8), || true, |_| write())
        };
        std::thread::scope(|s| {
            let place = &place;
            let ((entered, inside), (release, released)) = (channel(), channel::<()>());
            s.spawn(move || {
                assert!(place(0, 0, &|| {
                    entered.send(()).unwrap();
                    let _ = released.recv_timeout(long);
                }));
            });
            inside.recv_timeout(long).unwrap();
            let (other_done, other) = channel();
            s.spawn(move || other_done.send(place(1, 1, &|| ())).unwrap());
            assert_eq!(other.recv_timeout(long), Ok(true));
            let (same_done, same) = channel();
            s.spawn(move || same_done.send(place(1, 0, &|| ())).unwrap());
            assert!(same.recv_timeout(short).is_err(), "two writers in one stripe");
            n.cut.store(1, SeqCst);
            let ended = (n.epoch.fetch_add(1, SeqCst) & 1) as usize;
            let (lanes, (cut_done, cut)) = (&lanes, channel());
            s.spawn(move || {
                lanes.iter().for_each(|lane| super::wait_landed(&lane.writing[ended]));
                cut_done.send(()).unwrap();
            });
            assert!(cut.recv_timeout(short).is_err(), "a cut ahead of the bytes");
            release.send(()).unwrap();
            cut.recv_timeout(long).unwrap();
            assert_eq!(same.recv_timeout(long), Ok(false), "decided behind the cut, ahead of its execute");
        });
    }

    #[test]
    fn writers_of_other_bytes_of_a_stripe_go_side_by_side() {
        use std::sync::mpsc::channel;
        use std::time::Duration;
        let (long, short) = (Duration::from_secs(20), Duration::from_millis(30));
        for (keeps, alone) in [(WAYS[0], true), (WAYS[1], false), ((|| Keeps::Both) as fn() -> Keeps, true)] {
            let (m, n) = (Marks { keeps, ..idle(1, 0) }, Numbers::default());
            let lanes: [Lane; 2] = std::array::from_fn(|_| Lane::new());
            let place = |lane: usize, at: usize, write: &dyn Fn()| {
                assert!(m.place(&lanes[lane], &n.clock(), || 0, (at, at + 92), || true, |_| write()));
            };
            std::thread::scope(|s| {
                let place = &place;
                let ((entered, inside), (release, released)) = (channel(), channel::<()>());
                s.spawn(move || {
                    place(0, 768, &|| {
                        entered.send(()).unwrap();
                        let _ = released.recv_timeout(long);
                    });
                });
                inside.recv_timeout(long).unwrap();
                let ends = [(1536, alone), (800, true)].map(|(at, waits)| {
                    let (done, end) = channel();
                    s.spawn(move || {
                        place(1, at, &|| ());
                        done.send(()).unwrap();
                    });
                    assert_eq!(end.recv_timeout(if waits { short } else { long }).is_err(), waits, "{:?}, at {at}", keeps());
                    end
                });
                release.send(()).unwrap();
                for (end, waited) in ends.into_iter().zip([alone, true]) {
                    if waited {
                        end.recv_timeout(long).unwrap();
                    }
                }
            });
        }
    }

    #[test]
    fn writers_of_the_same_bytes_wait_for_each_other_across_a_change_of_turn() {
        use std::cell::Cell;
        use std::sync::mpsc::channel;
        use std::time::Duration;
        thread_local! {
            static TURN: Cell<Keeps> = const { Cell::new(Keeps::Units) };
        }
        let (long, short) = (Duration::from_secs(20), Duration::from_millis(30));
        for (first, then) in [(Keeps::Units, Keeps::Both), (Keeps::Both, Keeps::Units)] {
            let (m, n) = (Marks { keeps: || TURN.get(), ..idle(1, 0) }, Numbers::default());
            let lanes: [Lane; 2] = std::array::from_fn(|_| Lane::new());
            let place = |lane: usize, turn: Keeps, write: &dyn Fn()| {
                TURN.set(turn);
                assert!(m.place(&lanes[lane], &n.clock(), || 0, (768, 860), || true, |_| write()));
            };
            std::thread::scope(|s| {
                let place = &place;
                let ((entered, inside), (release, released), (done, end)) = (channel(), channel::<()>(), channel());
                s.spawn(move || {
                    place(0, first, &|| {
                        entered.send(()).unwrap();
                        let _ = released.recv_timeout(long);
                    });
                });
                inside.recv_timeout(long).unwrap();
                s.spawn(move || {
                    place(1, then, &|| ());
                    done.send(()).unwrap();
                });
                assert!(end.recv_timeout(short).is_err(), "{then:?} beside {first:?}");
                release.send(()).unwrap();
                end.recv_timeout(long).unwrap();
            });
        }
    }

    #[test]
    fn a_submission_sees_what_was_announced_before_its_copies_were_taken() {
        WAYS.into_iter().for_each(announced_then_seen);
    }

    fn announced_then_seen(keeps: fn() -> Keeps) {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
        const WORDS: usize = 3 * SPAN / 8;
        const THREADS: usize = 4;
        const ROUNDS: u64 = 4_000;
        let words = || (0..WORDS).map(|_| AtomicU64::new(0)).collect::<Box<[AtomicU64]>>();
        let (title, card, said) = (words(), words(), words());
        let (m, n) = (Marks { keeps, ..idle(3, card.as_ptr() as usize) }, Numbers::default());
        let lanes: [Lane; THREADS] = std::array::from_fn(|_| Lane::new());
        let feed: Mutex<Vec<(usize, Vec<u64>)>> = Mutex::new(Vec::new());
        let left = AtomicUsize::new(THREADS);
        std::thread::scope(|s| {
            for t in 0..THREADS {
                let (title, card, said, m, n, lanes, feed, left) = (&title, &card, &said, &m, &n, &lanes, &feed, &left);
                s.spawn(move || {
                    let mut x = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(t as u64 + 1);
                    let mut next = |most: usize| {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        (x % most as u64) as usize
                    };
                    for round in 1..=ROUNDS {
                        let a = SPAN / 8 * (1 + next(2)) - 64 + next(1024);
                        let b = a + 1 + next(96);
                        for w in (a..b).filter(|w| w % THREADS == t) {
                            title[w].store(round, Release);
                        }
                        let range = (a * 8, b * 8);
                        let placed = m.place(&lanes[t], &n.clock(), || n.finished.load(Acquire), range, || true, |dst| {
                            assert_eq!(dst as usize, card[a].as_ptr() as usize);
                            let taken: Vec<u64> = title[a..b].iter().map(|w| w.load(Acquire)).collect();
                            if next(8) == 0 {
                                std::thread::yield_now();
                            }
                            card[a..b].iter().zip(taken).for_each(|(w, value)| w.store(value, Relaxed));
                        });
                        if !placed {
                            let _order = m.hold(range.0, range.1);
                            let mut feed = feed.lock().unwrap();
                            m.queued(range.0, range.1);
                            feed.push((a, title[a..b].iter().map(|w| w.load(Acquire)).collect()));
                        }
                        for w in (a..b).filter(|w| w % THREADS == t) {
                            said[w].store(round, Release);
                        }
                    }
                    left.fetch_sub(1, Release);
                });
            }
            let landed = |ended: u64| lanes.iter().for_each(|lane| super::wait_landed(&lane.writing[(ended & 1) as usize]));
            for number in 1.. {
                let last = left.load(Acquire) == 0;
                let before: Vec<u64> = said.iter().map(|w| w.load(Acquire)).collect();
                let (copies, ended) = {
                    let mut feed = feed.lock().unwrap();
                    let copies = std::mem::take(&mut *feed);
                    m.sent(copies.iter().map(|(at, words)| (8 * *at as u64, 8 * words.len() as u64)), number);
                    (copies, n.epoch.fetch_add(1, SeqCst))
                };
                landed(ended);
                for (at, words) in &copies {
                    for (to, word) in card[*at..].iter().zip(words) {
                        to.store(*word, Relaxed);
                    }
                }
                let ended = {
                    let _feed = feed.lock().unwrap();
                    n.cut.store(number, Release);
                    n.epoch.fetch_add(1, SeqCst)
                };
                landed(ended);
                let behind = card.iter().zip(&before).position(|(on, said)| on.load(Acquire) < *said);
                assert_eq!(behind, None, "submission {number} misses an announcement");
                let first_seen: Vec<usize> = (0..3).filter(|&s| m.direct[s].load(Acquire) == number).collect();
                let shown = || -> Vec<u64> {
                    let stripe = |s: &usize| card[s * SPAN / 8..(s + 1) * SPAN / 8].iter().map(|w| w.load(Acquire));
                    first_seen.iter().flat_map(stripe).collect()
                };
                let seen = shown();
                n.executed.store(number, Release);
                std::thread::yield_now();
                assert!(seen == shown(), "submission {number} saw its bytes change");
                n.finished.store(number, Release);
                if last {
                    break;
                }
            }
        });
        assert!(card.iter().zip(&title).all(|(on, title)| on.load(Relaxed) == title.load(Relaxed)));
    }

    #[test]
    fn the_switch_is_auto_and_auto_is_on_with_resizable_bar() {
        let card = Card { typed: true, rebar: true, shared: false, dedicated: 16 << 30 };
        assert_eq!(Setting::of_auto(None), Setting::Auto);
        assert!(decide_fed_heap_direct(Setting::of_auto(None), card));
        assert!(!decide_fed_heap_direct(Setting::of_auto(None), Card { rebar: false, ..card }));
        for value in ["on", "1", " TRUE "] {
            assert_eq!(Setting::of_auto(Some(value)), Setting::On, "{value}");
            assert!(decide_fed_heap_direct(Setting::of_auto(Some(value)), card), "{value}");
        }
        for value in ["0", "off", " false ", "OFF"] {
            assert_eq!(Setting::of_auto(Some(value)), Setting::Off, "{value}");
        }
        assert_eq!(Setting::of_auto(Some("unknown")), Setting::Auto);
    }

    #[test]
    fn no_upload_heaps_falls_back_to_the_copy_queue() {
        let without = Card { dedicated: 16 << 30, ..Card::default() };
        assert!(!decide_fed_heap_direct(Setting::On, without));
        assert!(!decide_fed_heap_direct(Setting::Auto, without));
        assert!(!decide_fed_heap_direct(Setting::Off, Card { typed: true, rebar: true, shared: true, ..without }));
        assert!(decide_fed_heap_direct(Setting::Auto, Card { shared: true, ..without }), "nothing to copy to");
    }

    #[test]
    fn post_cut_window_and_epoch_wait() {
        use std::sync::atomic::Ordering::Relaxed;
        let cut = super::CUT.load(Relaxed).max(super::EXECUTED.load(Relaxed)) + 1;
        super::cut_locked(cut);
        assert!(super::post_cut(), "a cut without an execute must read as post-cut");
        super::executed(cut);
        assert!(!super::post_cut(), "the execute must close the window");
        let epoch = super::writing(1);
        let waited = super::cut_locked(super::CUT.load(Relaxed) + 1);
        assert_eq!(waited, epoch);
        std::thread::scope(|s| {
            let waiter = s.spawn(|| super::wait_written(waited));
            std::thread::sleep(std::time::Duration::from_millis(20));
            assert!(!waiter.is_finished(), "the cut must wait for the entered write's bytes");
            super::written(epoch, 1);
            waiter.join().unwrap();
        });
        super::executed(super::CUT.load(Relaxed));
        assert!(!super::post_cut());
    }
}
