use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

const SPAN: usize = 64 << 10;

const COPY_SPAN: usize = 4 << 10;
const _: () = assert!(COPY_SPAN <= SPAN && SPAN.is_multiple_of(COPY_SPAN));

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

struct Marks {
    copy: Box<[AtomicU64]>,
    direct: Box<[AtomicU64]>,
    page: usize,
}

fn stripes_of(from: usize, to: usize) -> std::ops::RangeInclusive<usize> {
    spans_of(from, to, SPAN)
}

fn spans_of(from: usize, to: usize, span: usize) -> std::ops::RangeInclusive<usize> {
    from / span..=(to - 1) / span
}

impl Marks {
    fn new(heap_len: usize) -> Marks {
        Marks::with_page(heap_len, copy_span())
    }

    fn with_page(heap_len: usize, page: usize) -> Marks {
        Marks {
            copy: (0..heap_len.div_ceil(page)).map(|_| AtomicU64::new(PENDING)).collect(),
            direct: (0..heap_len.div_ceil(SPAN)).map(|_| AtomicU64::new(0)).collect(),
            page,
        }
    }

    fn check(&self, from: usize, to: usize, finished: u64, cut: u64) -> Verdict {
        for s in spans_of(from, to, self.page) {
            let Some(c) = self.copy.get(s) else { return Verdict::CopyPending };
            if c.load(Relaxed) > finished {
                return Verdict::CopyPending;
            }
        }
        for s in stripes_of(from, to) {
            let Some(d) = self.direct.get(s) else { return Verdict::CopyPending };
            if !may_write(0, d.load(Relaxed), finished, cut) {
                return Verdict::InFlight;
            }
        }
        Verdict::InPlace
    }

    fn wrote(&self, from: usize, to: usize, cut: u64) {
        for s in stripes_of(from, to) {
            if let Some(d) = self.direct.get(s) {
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

static STRIPE_ORDER: OnceLock<Box<[std::sync::Mutex<()>]>> = OnceLock::new();

pub(super) type Order = smallvec::SmallVec<[std::sync::MutexGuard<'static, ()>; 4]>;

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

static EPOCH: AtomicU64 = AtomicU64::new(0);
static WRITING: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

static COUNTS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

pub(super) fn in_use() -> bool {
    MARKS.get().is_some()
}

pub(super) fn start(heap_len: usize) {
    let _ = MARKS.set(Marks::new(heap_len));
    let _ = STRIPE_ORDER.set((0..heap_len.div_ceil(SPAN)).map(|_| std::sync::Mutex::new(())).collect());
}

pub(super) fn post_cut() -> bool {
    CUT.load(Acquire) != EXECUTED.load(Acquire)
}

pub(super) fn may(from: usize, to: usize) -> bool {
    let Some(m) = MARKS.get() else { return false };
    if post_cut() {
        COUNTS[4].fetch_add(1, Relaxed);
        COUNTS[5].fetch_add((to - from) as u64, Relaxed);
        return false;
    }
    let verdict = m.check(from, to, crate::host::finished(), CUT.load(Relaxed));
    let bytes = (to - from) as u64;
    match verdict {
        Verdict::InPlace => {}
        Verdict::CopyPending => {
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
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::x86_64::_mm_sfence()
    };
    #[cfg(not(target_arch = "x86_64"))]
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
    let writing = &WRITING[(epoch & 1) as usize];
    if writing.fetch_sub(n as u64, std::sync::atomic::Ordering::SeqCst) == n as u64
        && WAITING.load(std::sync::atomic::Ordering::SeqCst) != 0
    {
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
    CUT.fetch_max(number, Relaxed);
    EPOCH.fetch_add(1, Relaxed)
}

pub(super) fn cut_now() -> u64 {
    CUT.load(Relaxed)
}

pub(super) fn take_locked() -> u64 {
    EPOCH.fetch_add(1, Relaxed)
}

pub(super) fn executed(number: u64) {
    EXECUTED.fetch_max(number, Relaxed);
}

pub(super) fn write_order(pieces: impl Iterator<Item = (usize, usize)>) -> Order {
    let Some(locks) = STRIPE_ORDER.get().filter(|_| stripes_apart()) else {
        return smallvec::smallvec![WRITE_ORDER.lock().unwrap_or_else(|e| e.into_inner())];
    };
    stripes_met(pieces, locks.len())
        .into_iter()
        .map(|s| locks[s].lock().unwrap_or_else(|e| e.into_inner()))
        .collect()
}

pub(super) fn wait_written(epoch: u64) {
    let writing = &WRITING[(epoch & 1) as usize];
    for _ in 0..2_000 {
        if writing.load(Acquire) == 0 {
            return;
        }
        std::hint::spin_loop();
    }
    if waits_by_address() {
        WAITING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        loop {
            let now = writing.load(std::sync::atomic::Ordering::SeqCst);
            if now == 0 {
                break;
            }
            sleep_on(writing, now);
        }
        WAITING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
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

pub(super) fn line(frames: f64) {
    let c: [u64; 6] = std::array::from_fn(|i| COUNTS[i].swap(0, Relaxed));
    if MARKS.get().is_none() {
        return;
    }
    let all = c[0] + c[2] + c[4];
    tracing::info!(
        "the fed graphics heap written in place (COROQ_FED_HEAP_DIRECT) per frame: {:.0} ranges ({:.2} MB); \
         queued instead, a copy into the stripe still pending {:.1} ({:.3} MB), \
         the stripe seen by a submission in flight {:.1} ({:.3} MB); {:.2} % in place",
        c[0] as f64 / frames,
        c[1] as f64 / 1e6 / frames,
        c[2] as f64 / frames,
        c[3] as f64 / 1e6 / frames,
        c[4] as f64 / frames,
        c[5] as f64 / 1e6 / frames,
        if all == 0 { 0.0 } else { 100.0 * c[0] as f64 / all as f64 },
    );
}

#[cfg(test)]
mod tests {
    use super::{Marks, PENDING, SPAN, Verdict, may_write};
    use crate::host::gpu_upload::{Card, Setting, decide_fed_heap_direct};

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
    fn untouched_stripes_are_written_in_place() {
        assert!(may_write(0, 0, 0, 0));
        assert!(may_write(3, 2, 5, 8));
    }

    #[test]
    fn a_copy_not_cut_yet_holds_past_finished_submissions() {
        let m = Marks::new(4 * SPAN);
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
        let m = Marks::new(3 * SPAN + 1);
        assert_eq!(m.check(0, 1, 50, 50), Verdict::CopyPending);
        assert_eq!(m.check(3 * SPAN, 3 * SPAN + 1, 50, 50), Verdict::CopyPending);
        m.sent([(0, (3 * SPAN + 1) as u64)].into_iter(), 51);
        assert_eq!(m.check(0, 3 * SPAN + 1, 50, 51), Verdict::CopyPending);
        assert_eq!(m.check(0, 3 * SPAN + 1, 51, 51), Verdict::InPlace);
        assert_eq!(m.check(4 * SPAN, 4 * SPAN + 1, 51, 51), Verdict::CopyPending);
    }

    #[test]
    fn a_write_in_place_holds_its_stripe_while_its_first_viewer_runs() {
        let m = Marks::new(2 * SPAN);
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
        let m = Marks::with_page(2 * SPAN, COPY_SPAN);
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
        let coarse = Marks::with_page(2 * SPAN, SPAN);
        coarse.sent([(0, 2 * SPAN as u64)].into_iter(), 1);
        coarse.queued(100, 300);
        assert_eq!(coarse.check(COPY_SPAN, COPY_SPAN + 64, 1, 1), Verdict::CopyPending);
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

    #[test]
    fn the_switch_is_auto_and_auto_is_on_with_resizable_bar() {
        let card = Card { typed: true, rebar: true, dedicated: 16 << 30 };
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
        let without = Card { typed: false, rebar: false, dedicated: 16 << 30 };
        assert!(!decide_fed_heap_direct(Setting::On, without));
        assert!(!decide_fed_heap_direct(Setting::Auto, without));
        assert!(!decide_fed_heap_direct(Setting::Off, Card { typed: true, rebar: true, dedicated: 16 << 30 }));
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
