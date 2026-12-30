// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::{DXGI_FRAME_STATISTICS, IDXGISwapChain3};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use super::frame_chain::cycles as thread_cycles;
use super::present_times::Chain;

pub(crate) const SWITCH: &str = "COROQ_LONG_PRESENT_MS";
const LONG: Duration = Duration::from_millis(50);
const SAID_FROM: Duration = Duration::from_millis(1);
const SAID_FROM_A_MARK: Duration = Duration::from_micros(100);
const LINES: u32 = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum Part {
    Rest,
    GameWaits,
    HeldLists,
    GameRate,
    Reflex,
    CardCalls,
    Submissions,
    Landings,
    SwapChain,
    Emptied,
    Generator,
    Upscaler,
    GraphicsTurn,
    QueueTurn,
    Lists,
    PresentQueue,
    PresentLists,
    OneAtATime,
    Present,
    Screen,
    Card,
    Middle,
    Room,
    Pictures,
    OwnList,
    ItsOwnCall,
    WorkBefore,
}

const PARTS: [(Part, &str); 27] = [
    (Part::Rest, "the rest"),
    (Part::GameWaits, "the waits of the title's own queues"),
    (Part::HeldLists, "the lists held back let go"),
    (Part::GameRate, "the title's own rate"),
    (Part::Reflex, "Reflex"),
    (Part::CardCalls, "the thread of the card's calls"),
    (Part::Submissions, "the lock on the submissions"),
    (Part::Landings, "earlier work still on the card"),
    (Part::SwapChain, "the lock on the swap chain"),
    (Part::Emptied, "the queues emptied for a new swap chain"),
    (Part::Generator, "the lock on the generated images"),
    (Part::Upscaler, "the lock on the upscaler"),
    (Part::GraphicsTurn, "the turn on the graphics queue"),
    (Part::QueueTurn, "the turn on every queue"),
    (Part::Lists, "lists given to the driver"),
    (Part::PresentQueue, "the lock on the presenting queue"),
    (Part::PresentLists, "work given to the driver for the presenting queue"),
    (Part::OneAtATime, "one image at a time"),
    (Part::Present, "the swap chain's Present"),
    (Part::Screen, "the screen"),
    (Part::Card, "the card, before the image in the middle"),
    (Part::Middle, "the image in the middle made ready"),
    (Part::Room, "room before Present"),
    (Part::Pictures, "the pictures to generate in made"),
    (Part::OwnList, "our list recorded"),
    (Part::ItsOwnCall, "the generator's own call"),
    (Part::WorkBefore, "the work before it let go"),
];

impl Part {
    fn name(self) -> &'static str {
        PARTS[self as usize].1
    }

    fn at(index: u8) -> Option<Part> {
        PARTS.get(usize::from(index)).map(|part| part.0)
    }

    fn is_a_lock(self) -> bool {
        use Part::{Generator, GraphicsTurn, PresentQueue, QueueTurn, Submissions, SwapChain, Upscaler};
        matches!(self, Submissions | SwapChain | Generator | Upscaler | GraphicsTurn | QueueTurn | PresentQueue)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Who {
    Title,
    Pacer,
}

const WHO: [(Who, &str); 2] = [(Who::Title, "the title's thread"), (Who::Pacer, "the thread that spaces the images")];
const IDLE: u8 = u8::MAX;

struct Board([AtomicU8; WHO.len()]);

impl Board {
    const fn new() -> Board {
        Board([const { AtomicU8::new(IDLE) }; WHO.len()])
    }

    fn is_at(&self, who: Who, part: u8) {
        self.0[who as usize].store(part, Relaxed);
    }

    fn the_other_is_at(&self, who: Who) -> Option<Part> {
        let (other, _) = WHO.iter().find(|(other, _)| *other != who)?;
        Part::at(self.0[*other as usize].load(Relaxed))
    }
}

static BOARD: Board = Board::new();
static LONGER: AtomicU32 = AtomicU32::new(0);
static CHAIN: Mutex<Option<Chain>> = Mutex::new(None);

pub(crate) fn watch(swap_chain: &IDXGISwapChain3) {
    *CHAIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Chain(swap_chain.clone()));
}

pub(crate) fn detach() {
    *CHAIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    sent: u32,
    taken: u32,
    refreshes_since: u32,
    counted_ms_ago: f64,
}

impl Shown {
    fn read() -> Option<Shown> {
        let chain = CHAIN.try_lock().ok()?;
        let chain = &chain.as_ref()?.0;
        let mut told = DXGI_FRAME_STATISTICS::default();
        let (mut now, mut a_second) = (0i64, 0i64);
        let sent = unsafe {
            let sent = chain.GetLastPresentCount().ok()?;
            chain.GetFrameStatistics(&mut told).ok()?;
            QueryPerformanceCounter(&mut now);
            QueryPerformanceFrequency(&mut a_second);
            sent
        };
        Shown::from(sent, &told, now, a_second)
    }

    fn from(sent: u32, told: &DXGI_FRAME_STATISTICS, now: i64, a_second: i64) -> Option<Shown> {
        (told.PresentCount != 0 && told.SyncQPCTime > 0 && a_second > 0).then(|| Shown {
            sent,
            taken: told.PresentCount,
            refreshes_since: told.SyncRefreshCount.saturating_sub(told.PresentRefreshCount),
            counted_ms_ago: (now - told.SyncQPCTime) as f64 * 1e3 / a_second as f64,
        })
    }

    fn said(told: Option<Shown>) -> String {
        let Some(Shown { sent, taken, refreshes_since, counted_ms_ago }) = told else {
            return "Windows did not say what the screen shows".to_owned();
        };
        let waiting = sent.saturating_sub(taken);
        format!(
            "at its end Windows had shown image {taken} of the {sent} sent ({waiting} not shown yet), {refreshes_since} refreshes \
             before the last one it counted, {counted_ms_ago:.1} ms ago"
        )
    }
}

thread_local! {
    static OPEN: RefCell<Option<Laps>> = const { RefCell::new(None) };
}

type Spent = [Duration; PARTS.len()];

struct Laps {
    board: &'static Board,
    who: Who,
    began: Instant,
    ticks: u64,
    cycles: u64,
    part: Part,
    since: Instant,
    spent: Spent,
    times: [u16; PARTS.len()],
    stay: Spent,
    longest: [(Duration, u16); PARTS.len()],
    met: Option<(Part, Part)>,
}

impl Laps {
    fn begin(board: &'static Board, who: Who, now: Instant) -> Laps {
        board.is_at(who, Part::Rest as u8);
        Laps {
            board,
            who,
            began: now,
            ticks: ticks(),
            cycles: thread_cycles(),
            part: Part::Rest,
            since: now,
            spent: [Duration::ZERO; PARTS.len()],
            times: [0; PARTS.len()],
            stay: [Duration::ZERO; PARTS.len()],
            longest: [(Duration::ZERO, 0); PARTS.len()],
            met: None,
        }
    }

    fn goes_to(&mut self, part: Part, now: Instant) -> Part {
        let (at, took) = (self.part as usize, now.saturating_duration_since(self.since));
        self.spent[at] += took;
        self.stay[at] += took;
        self.longest[at] = self.longest[at].max((self.stay[at], self.times[at]));
        self.since = now;
        self.board.is_at(self.who, part as u8);
        std::mem::replace(&mut self.part, part)
    }

    fn enters(&mut self, part: Part, now: Instant) -> Part {
        let count = &mut self.times[part as usize];
        *count = count.saturating_add(1);
        self.stay[part as usize] = Duration::ZERO;
        if part.is_a_lock() {
            self.met = self.board.the_other_is_at(self.who).map(|there| (part, there)).or(self.met);
        }
        self.goes_to(part, now)
    }

    fn spent_by(&self, now: Instant) -> Spent {
        let mut spent = self.spent;
        spent[self.part as usize] += now.saturating_duration_since(self.since);
        spent
    }

    fn ran(&self, now: Instant) -> Duration {
        let ticks = ticks().saturating_sub(self.ticks).max(1);
        let cycles = thread_cycles().saturating_sub(self.cycles).min(ticks);
        now.saturating_duration_since(self.began).mul_f64(cycles as f64 / ticks as f64)
    }

    fn line(&self, whole: Duration, ran: Duration, frame: u64, nth: u32, longer_than: Duration) -> String {
        let parts = named(&self.spent, SAID_FROM, |i| match self.times[i] {
            0 | 1 => String::new(),
            times if self.longest[i].0 < SAID_FROM => format!(" in {times}"),
            times => format!(" in {times}, the longest {:.1} ms, number {}", ms(self.longest[i].0), self.longest[i].1),
        });
        let met = self.met.map_or(String::new(), |(lock, there)| {
            let other = WHO.iter().find(|(who, _)| *who != self.who).map_or("", |(_, name)| name);
            format!("; at the last lock it stood behind ({}), {other} was at: {}", lock.name(), there.name())
        });
        format!(
            "a long present: {:.1} ms on {}, {:.1} of them at work: {}{met}; frame {frame}, number {nth} over {} ms ({SWITCH}, 0 \
             for none)",
            ms(whole),
            WHO[self.who as usize].1,
            ms(ran),
            if parts.is_empty() { "no part over 1 ms".to_owned() } else { parts.join(", ") },
            longer_than.as_millis(),
        )
    }
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

fn named(spent: &Spent, from: Duration, of: impl Fn(usize) -> String) -> Vec<String> {
    let mut parts: Vec<usize> = (0..PARTS.len()).filter(|&i| spent[i] >= from).collect();
    parts.sort_by_key(|&i| std::cmp::Reverse(spent[i]));
    parts.into_iter().map(|i| format!("{} {:.1} ms{}", PARTS[i].1, ms(spent[i]), of(i))).collect()
}

pub(crate) struct Mark {
    at: Instant,
    spent: Spent,
}

pub(crate) fn marked() -> Option<Mark> {
    let at = Instant::now();
    with(|open| open.as_ref().map(|laps| Mark { at, spent: laps.spent_by(at) })).flatten()
}

impl Mark {
    pub(crate) fn parts(&self) -> Option<String> {
        let now = Instant::now();
        let by_now = with(|open| open.as_ref().map(|laps| laps.spent_by(now))).flatten()?;
        let since = std::array::from_fn(|i| by_now[i].saturating_sub(self.spent[i]));
        let parts = named(&since, SAID_FROM_A_MARK, |_| String::new());
        Some(format!("{:.1} ms: {}", ms(now.saturating_duration_since(self.at)), parts.join(", ")))
    }
}

fn long_by(value: Option<&str>) -> Option<Duration> {
    match value.map(|value| value.trim().parse::<u64>()) {
        Some(Ok(0)) => None,
        Some(Ok(ms)) => Some(Duration::from_millis(ms)),
        _ => Some(LONG),
    }
}

fn longer_than() -> Option<Duration> {
    static ASKED: OnceLock<Option<Duration>> = OnceLock::new();
    *ASKED.get_or_init(|| long_by(std::env::var(SWITCH).ok().as_deref()))
}

#[must_use]
pub(crate) struct Whole {
    frame: Option<u64>,
    longer_than: Duration,
}

pub(crate) fn begin(who: Who, frame: u64) -> Whole {
    begin_on(&BOARD, longer_than(), who, frame)
}

fn begin_on(board: &'static Board, longer_than: Option<Duration>, who: Who, frame: u64) -> Whole {
    let opens = longer_than.is_some()
        && with(|open| {
            let first = open.is_none();
            if first {
                *open = Some(Laps::begin(board, who, Instant::now()));
            }
            first
        })
        .unwrap_or(false);
    Whole { frame: opens.then_some(frame), longer_than: longer_than.unwrap_or(LONG) }
}

fn with<R>(of: impl FnOnce(&mut Option<Laps>) -> R) -> Option<R> {
    OPEN.try_with(|open| open.try_borrow_mut().ok().map(|mut open| of(&mut open))).ok().flatten()
}

impl Whole {
    fn over(&mut self) -> Option<String> {
        let frame = self.frame.take()?;
        let mut laps = with(Option::take).flatten()?;
        let now = Instant::now();
        laps.goes_to(Part::Rest, now);
        laps.board.is_at(laps.who, IDLE);
        let whole = now.saturating_duration_since(laps.began);
        if whole < self.longer_than {
            return None;
        }
        let nth = LONGER.fetch_add(1, Relaxed) + 1;
        (nth <= LINES || cfg!(test)).then(|| {
            let ran = laps.ran(now);
            format!("{}; {}", laps.line(whole, ran, frame, nth, self.longer_than), Shown::said(Shown::read()))
        })
    }
}

impl Drop for Whole {
    fn drop(&mut self) {
        if let Some(line) = self.over() {
            tracing::info!(target: "coroq_gpu::host", "{line}");
        }
    }
}

#[must_use]
pub(crate) struct Inside(Option<Part>);

#[inline]
pub(crate) fn inside(part: Part) -> Inside {
    Inside(with(|open| open.as_mut().map(|laps| laps.enters(part, Instant::now()))).flatten())
}

impl Drop for Inside {
    fn drop(&mut self) {
        if let Some(before) = self.0 {
            with(|open| open.as_mut().map(|laps| laps.goes_to(before, Instant::now())));
        }
    }
}

pub(crate) fn locked<T>(part: Part, of: &Mutex<T>) -> MutexGuard<'_, T> {
    match of.try_lock() {
        Ok(held) => held,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let _part = inside(part);
            of.lock().unwrap_or_else(|e| e.into_inner())
        }
    }
}

#[cfg(test)]
pub(crate) fn spent_in(part: Part, work: impl FnOnce()) -> Duration {
    let whole = begin_on(&BOARD, Some(LONG), Who::Title, 1);
    assert!(whole.frame.is_some(), "one is open already");
    work();
    with(|open| open.as_ref().map(|laps| laps.spent[part as usize])).flatten().expect("the one just opened")
}

fn ticks() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    const A_WHILE: Duration = Duration::from_millis(30);

    fn board() -> &'static Board {
        Box::leak(Box::new(Board::new()))
    }

    fn over(board: &'static Board, longer_than: Duration, work: impl FnOnce()) -> Option<String> {
        let mut whole = begin_on(board, Some(longer_than), Who::Title, 7);
        work();
        whole.over()
    }

    fn ms_of(line: &str, part: Part) -> f64 {
        let named = format!("{} ", part.name());
        let after = line.split(": ").nth(2).and_then(|parts| parts.split(&named).nth(1)).unwrap_or("0");
        after.split(' ').next().and_then(|ms| ms.parse().ok()).unwrap_or_else(|| panic!("{}: {line}", part.name()))
    }

    #[test]
    fn every_part_is_where_its_number_says_and_has_a_name_of_its_own() {
        for (n, (part, name)) in PARTS.iter().enumerate() {
            assert_eq!((*part as usize, part.name(), Part::at(n as u8)), (n, *name, Some(*part)));
            assert_eq!(PARTS.iter().filter(|(_, other)| other == name).count(), 1, "{name}");
        }
        assert_eq!(Part::at(IDLE), None);
        for (n, (who, _)) in WHO.iter().enumerate() {
            assert_eq!(*who as usize, n);
        }
    }

    #[test]
    fn fifty_milliseconds_unless_told_and_0_is_off() {
        assert_eq!([None, Some(""), Some("no")].map(long_by), [Some(LONG); 3]);
        assert_eq!([Some("0"), Some(" 120 ")].map(long_by), [None, Some(Duration::from_millis(120))]);
        assert!(begin_on(board(), None, Who::Title, 1).over().is_none());
        assert!(inside(Part::Present).0.is_none(), "nothing is open");
    }

    #[test]
    fn what_windows_shows_is_told_with_the_images_it_still_holds() {
        let counts = DXGI_FRAME_STATISTICS { PresentCount: 40, PresentRefreshCount: 900, SyncRefreshCount: 903, ..Default::default() };
        let told = DXGI_FRAME_STATISTICS { SyncQPCTime: 5_000, ..counts };
        let shown = Shown::from(42, &told, 25_000, 10_000_000);
        assert_eq!(shown, Some(Shown { sent: 42, taken: 40, refreshes_since: 3, counted_ms_ago: 2.0 }));
        let said = Shown::said(shown);
        assert!(said.contains("image 40 of the 42 sent (2 not shown yet), 3 refreshes before") && said.ends_with("2.0 ms ago"), "{said}");
        assert_eq!(Shown::from(42, &DXGI_FRAME_STATISTICS::default(), 25_000, 10_000_000), None, "nothing shown yet");
        let line = over(board(), Duration::ZERO, || ()).expect("every one is said");
        assert!(line.ends_with(&Shown::said(None)), "{line}");
    }

    #[test]
    fn from_a_mark_each_part_has_what_it_took_since_and_no_more() {
        assert!(marked().is_none(), "nothing is open");
        let mut said = String::new();
        over(board(), Duration::ZERO, || {
            let _whole = inside(Part::OwnList);
            std::thread::sleep(2 * A_WHILE);
            let mark = marked().expect("one is open");
            std::thread::sleep(A_WHILE);
            drop({
                let call = inside(Part::ItsOwnCall);
                std::thread::sleep(3 * A_WHILE);
                call
            });
            said = mark.parts().expect("it is open still");
        });
        let (whole, parts) = said.split_once(" ms: ").expect("the whole first");
        let took = |part: Part| {
            let after = parts.split(&format!("{} ", part.name())).nth(1).unwrap_or_else(|| panic!("{}: {said}", part.name()));
            Duration::from_secs_f64(after.split(' ').next().and_then(|ms| ms.parse::<f64>().ok()).expect("a number") / 1e3)
        };
        let whole = Duration::from_secs_f64(whole.parse::<f64>().expect("a number") / 1e3);
        let (list, call) = (took(Part::OwnList), took(Part::ItsOwnCall));
        assert!(call >= 3 * A_WHILE && list >= A_WHILE && call + list <= whole + Duration::from_millis(1), "{said}");
        assert!(list < call, "what came before the mark is left out: {said}");
        assert!(parts.starts_with(Part::ItsOwnCall.name()) && !parts.contains(Part::Rest.name()), "{said}");
    }

    #[test]
    fn a_present_that_is_not_long_says_nothing_and_leaves_nothing_open() {
        let board = board();
        assert_eq!(over(board, Duration::from_secs(60), || drop(inside(Part::Present))), None);
        assert!(inside(Part::Present).0.is_none());
        assert_eq!(board.0[Who::Title as usize].load(Relaxed), IDLE);
    }

    #[test]
    fn each_wait_has_its_part_and_the_one_around_it_does_not_count_it_again() {
        let line = over(board(), A_WHILE, || {
            let _outer = inside(Part::HeldLists);
            for _ in 0..2 {
                let _inner = inside(Part::Present);
                std::thread::sleep(A_WHILE);
            }
        })
        .expect("a long one");
        assert!(line.starts_with("a long present: ") && line.contains("frame 7"), "{line}");
        assert!(ms_of(&line, Part::Present) >= 60.0, "{line}");
        assert!(line.contains(" ms in 2"), "{line}");
        assert!(ms_of(&line, Part::HeldLists) < 30.0, "{line}");
    }

    #[test]
    fn the_longest_of_many_is_told_with_its_number_and_the_wait_inside_it_is_left_out() {
        let line = over(board(), A_WHILE, || {
            for n in 1..=4 {
                let _outer = inside(Part::Lists);
                std::thread::sleep(if n == 3 { 2 * A_WHILE } else { A_WHILE / 10 });
                drop(inside(Part::QueueTurn));
                std::thread::sleep(if n == 3 { A_WHILE } else { Duration::ZERO });
            }
        })
        .expect("a long one");
        let told = line.split(&format!("{} ", Part::Lists.name())).nth(1).expect("its part");
        let longest = told.split("in 4, the longest ").nth(1).unwrap_or_else(|| panic!("{line}"));
        let ms: f64 = longest.split(' ').next().and_then(|ms| ms.parse().ok()).expect("a number");
        assert!(ms >= 90.0 && ms < ms_of(&line, Part::Lists) && longest.contains(" ms, number 3"), "{line}");
    }

    #[test]
    fn a_lock_another_thread_holds_is_told_with_what_that_thread_was_at() {
        let (lock, board) = (std::sync::Arc::new(Mutex::new(())), board());
        let (tell, told) = channel();
        let theirs = lock.clone();
        let other = std::thread::spawn(move || {
            let _whole = begin_on(board, Some(Duration::from_secs(60)), Who::Pacer, 6);
            let _held = theirs.lock();
            let _part = inside(Part::PresentLists);
            tell.send(()).unwrap();
            std::thread::sleep(3 * A_WHILE);
        });
        told.recv().unwrap();
        let line = over(board, A_WHILE, || drop(locked(Part::Generator, &lock))).expect("a long one");
        other.join().unwrap();
        assert!(ms_of(&line, Part::Generator) >= 30.0, "{line}");
        let behind = format!("({}), {} was at: {}", Part::Generator.name(), WHO[1].1, Part::PresentLists.name());
        assert!(line.contains(&behind), "{line}");
        let free = over(board, Duration::ZERO, || drop(locked(Part::Generator, &lock))).expect("every one is said");
        assert!(!free.contains("lock"), "{free}");
    }
}
