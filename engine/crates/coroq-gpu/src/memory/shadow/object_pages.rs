// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::diag::turns::Turns;
use crate::memory::watch::{PagesSince, changed_unseen, pages_since};

const LEAST: usize = 128 << 10;
const NEAR: usize = 8 << 10;
const PIECES_MOST: usize = 64;
const MOSTLY_MOST: u32 = 6;

static READ_LATE: AtomicBool = AtomicBool::new(false);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_BUFOBJ_DIRTY_UPLOAD").ok().as_deref().map(str::trim) != Some("0");
        tracing::info!(
            on,
            "buffer objects: {} (COROQ_BUFOBJ_DIRTY_UPLOAD)",
            if on {
                "a write lock's close sends the pages written since the object last went up, and the whole object \
                 whenever those pages are not known"
            } else {
                "off, a write lock's close sends the whole object"
            }
        );
        on
    })
}

static TAKEN_TURNS: Turns = Turns::of("COROQ_TAKEN_CHANGED_PAGES");

fn taken_asked(value: Option<&str>) -> bool {
    !value.is_some_and(|v| ["0", "off", "false", "no"].iter().any(|s| v.trim().eq_ignore_ascii_case(s)))
}

fn taken_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = taken_asked(std::env::var("COROQ_TAKEN_CHANGED_PAGES").ok().as_deref());
        tracing::info!(
            on,
            "taken buffers: a write lock's close sends {} (COROQ_TAKEN_CHANGED_PAGES=0 sends the whole buffer; \
             COROQ_TURNS=COROQ_TAKEN_CHANGED_PAGES:2f compares both)",
            if on { "the pages written since the buffer last went up" } else { "the whole buffer" }
        );
        on
    })
}

pub(crate) fn object_bytes_changed(at: usize, len: usize) {
    let taken = || !crate::memory::regions::taken_meeting(at, len).is_empty() && taken_on();
    if (crate::memory::buffer_objects::meets(at, len) && on()) || taken() {
        crate::tape::note(crate::tape::Hook::BytesChanged, &[at as u64, len as u64], &[]);
        changed_unseen(at, len);
    }
}

pub(crate) fn object_bytes_come_late(at: usize, len: usize) {
    use crate::memory::regions::{in_coherent, meets_wc_heap};
    if (meets_wc_heap(at, len) || in_coherent(at, 0)) && (on() || taken_on()) && !READ_LATE.swap(true, Relaxed) {
        tracing::warn!(
            at = format_args!("{at:#x}"),
            len,
            "buffer objects: a read into their memory ends after its call returned; whole objects go up from now on"
        );
    }
}

type Pieces = Vec<(usize, usize)>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Whole {
    First,
    Mostly,
    Resting,
    Busy,
    Unwatched,
    ReadLate,
    Left,
    NotCut,
    OtherTurn,
}

const WHOLES: usize = Whole::OtherTurn as usize + 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Asks {
    Now,
    NotThisTurn,
    NoMore,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Went {
    Nothing,
    Pieces(usize),
    Whole(Whole, usize),
}

impl Went {
    pub(super) fn bytes(self) -> usize {
        match self {
            Went::Nothing => 0,
            Went::Pieces(bytes) | Went::Whole(_, bytes) => bytes,
        }
    }
}

#[derive(PartialEq, Eq, Debug)]
enum Due {
    Nothing,
    Pieces(u64),
    Whole(Whole, Option<u64>),
}

#[derive(Default)]
struct Known {
    held: Option<u64>,
    mostly: u32,
    rests: u32,
    unwatched: bool,
}

pub(super) struct Pages {
    known: Mutex<Known>,
    since: &'static Since,
}

const UNCHANGED: usize = 0;
const UNCHANGED_BYTES: usize = 1;
const PARTIAL: usize = 2;
const PARTIAL_RUNS: usize = 3;
const PARTIAL_BYTES: usize = 4;
const PARTIAL_OF: usize = 5;
const WHOLE_BYTES: usize = 6;
const WHY: usize = 7;

struct Since {
    counts: [AtomicU64; WHY + WHOLES],
    of: &'static str,
    switch: &'static str,
}

static OBJECTS: Since = Since::new("buffer objects", "COROQ_BUFOBJ_DIRTY_UPLOAD");
static TAKEN: Since = Since::new("taken buffers", "COROQ_TAKEN_CHANGED_PAGES");

impl Since {
    const fn new(of: &'static str, switch: &'static str) -> Since {
        Since { counts: [const { AtomicU64::new(0) }; WHY + WHOLES], of, switch }
    }

    fn add(&self, i: usize, n: usize) {
        self.counts[i].fetch_add(n as u64, Relaxed);
    }

    fn went_whole(&self, why: Whole, len: usize) -> Went {
        self.add(WHY + why as usize, 1);
        self.add(WHOLE_BYTES, len);
        Went::Whole(why, len)
    }
}

thread_local! {
    static SCRATCH: Cell<Pieces> = const { Cell::new(Vec::new()) };
}

impl Pages {
    fn new(since: &'static Since) -> Pages {
        Pages { known: Mutex::default(), since }
    }

    pub(super) fn of(len: usize) -> Option<Box<Pages>> {
        (len > LEAST && on()).then(|| Box::new(Pages::new(&OBJECTS)))
    }

    pub(super) fn of_taken(len: usize) -> Option<Box<Pages>> {
        (len > LEAST && taken_on()).then(|| Box::new(Pages::new(&TAKEN)))
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn close(
        &self,
        start: usize,
        end: usize,
        asks: Asks,
        whole: impl FnOnce() -> bool,
        written: impl FnOnce(&[(usize, usize)], u64) -> bool,
    ) -> Went {
        let len = end - start;
        let since = self.since;
        let mut known = self.known();
        let mut pieces = SCRATCH.try_with(Cell::take).unwrap_or_default();
        let due = match asks {
            Asks::Now => known.due(start, end, READ_LATE.load(Relaxed), &mut pieces),
            Asks::NotThisTurn => Due::Whole(Whole::OtherTurn, known.held.take()),
            Asks::NoMore => {
                known.held = None;
                Due::Whole(Whole::Left, None)
            }
        };
        let went = match due {
            Due::Nothing => {
                since.add(UNCHANGED, 1);
                since.add(UNCHANGED_BYTES, len);
                Went::Nothing
            }
            Due::Pieces(asked) => {
                let bytes = bytes(&pieces);
                if written(&pieces, bytes as u64) {
                    known.held = Some(asked);
                    since.add(PARTIAL, 1);
                    since.add(PARTIAL_RUNS, pieces.len());
                    since.add(PARTIAL_BYTES, bytes);
                    since.add(PARTIAL_OF, len);
                    Went::Pieces(bytes)
                } else {
                    known.held = whole().then_some(asked);
                    since.went_whole(Whole::NotCut, len)
                }
            }
            Due::Whole(why, asked) => {
                known.held = whole().then_some(asked).flatten();
                since.went_whole(why, len)
            }
        };
        drop(known);
        pieces.clear();
        let _ = SCRATCH.try_with(|scratch| scratch.set(pieces));
        went
    }
}

impl Known {
    fn due(&mut self, start: usize, end: usize, late: bool, pieces: &mut Pieces) -> Due {
        let held = self.held.take();
        if self.unwatched {
            return Due::Whole(Whole::Unwatched, None);
        }
        if late {
            return Due::Whole(Whole::ReadLate, None);
        }
        if self.rests > 0 {
            self.rests -= 1;
            return Due::Whole(Whole::Resting, None);
        }
        let asked = match pages_since(start, end, held.unwrap_or(u64::MAX), pieces) {
            PagesSince::Asked(asked) => asked,
            PagesSince::Busy => return Due::Whole(Whole::Busy, held),
            PagesSince::Unwatched => {
                self.unwatched = true;
                return Due::Whole(Whole::Unwatched, None);
            }
        };
        if held.is_none() {
            return Due::Whole(Whole::First, Some(asked));
        }
        join(pieces);
        if 2 * bytes(pieces) > end - start {
            self.mostly = (self.mostly + 1).min(MOSTLY_MOST);
            self.rests = (1 << self.mostly) - 2;
            return Due::Whole(Whole::Mostly, (self.rests == 0).then_some(asked));
        }
        self.mostly = 0;
        if pieces.is_empty() {
            self.held = Some(asked);
            return Due::Nothing;
        }
        Due::Pieces(asked)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Run {
    pub(crate) at: u64,
    pub(crate) offset: u64,
    pub(crate) len: u64,
}

pub(super) fn parts(pieces: &[(usize, usize)], start: usize) -> Vec<(u64, u64)> {
    pieces.iter().map(|&(from, to)| ((from - start) as u64, (to - from) as u64)).collect()
}

pub(super) fn runs(dst_at: u64, offset: u64, len: u64, parts: &[(u64, u64)]) -> impl Iterator<Item = Run> + '_ {
    let whole = parts.is_empty().then_some((0, len));
    whole.into_iter().chain(parts.iter().copied()).scan(offset, move |from, (at, len)| {
        let run = Run { at: dst_at + at, offset: *from, len };
        *from += len;
        Some(run)
    })
}

fn bytes(pieces: &Pieces) -> usize {
    pieces.iter().map(|&(a, b)| b - a).sum()
}

fn join(pieces: &mut Pieces) {
    pieces.sort_unstable();
    let mut near = NEAR;
    loop {
        pieces.dedup_by(|next, last| {
            let joined = next.0 <= last.1 + near;
            if joined {
                last.1 = last.1.max(next.1);
            }
            joined
        });
        if pieces.len() <= PIECES_MOST {
            return;
        }
        near *= 2;
    }
}

pub(super) fn taken_asks() -> Asks {
    if TAKEN_TURNS.on() { Asks::Now } else { Asks::NotThisTurn }
}

pub(crate) fn line() {
    [&OBJECTS, &TAKEN].into_iter().for_each(line_of);
}

fn line_of(since: &Since) {
    let s: [u64; WHY + WHOLES] = std::array::from_fn(|i| since.counts[i].swap(0, Relaxed));
    let wholes: u64 = s[WHY..].iter().sum();
    if s[UNCHANGED] + s[PARTIAL] + wholes == 0 {
        return;
    }
    let mb = |i: usize| s[i] as f64 / 1e6;
    let why = |w: Whole| s[WHY + w as usize];
    tracing::info!(
        "{} at their write locks' closes since the last line ({} on): nothing written {} ({:.2} MB not sent), the pages \
         written alone {} ({:.2} of {:.2} MB, {} runs), whole {} ({:.2} MB): first {}, mostly written {}, resting after \
         it {}, journal busy {}, not watched {}, a read ending late {}, out of the class {}, pages not cut {}, the other \
         turn {}",
        since.of,
        since.switch,
        s[UNCHANGED],
        mb(UNCHANGED_BYTES),
        s[PARTIAL],
        mb(PARTIAL_BYTES),
        mb(PARTIAL_OF),
        s[PARTIAL_RUNS],
        wholes,
        mb(WHOLE_BYTES),
        why(Whole::First),
        why(Whole::Mostly),
        why(Whole::Resting),
        why(Whole::Busy),
        why(Whole::Unwatched),
        why(Whole::ReadLate),
        why(Whole::Left),
        why(Whole::NotCut),
        why(Whole::OtherTurn),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::watch::tests::Watched;
    use crate::memory::watch::{ask_once, ask_once_end, writes_into};
    use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
    use std::time::Duration;

    const PAGE: usize = 4 << 10;

    #[test]
    fn the_pages_of_taken_buffers_are_on_unless_their_switch_says_no() {
        assert!([None, Some(""), Some("1"), Some("on"), Some("3")].into_iter().all(taken_asked));
        assert!(!["0", " off ", "FALSE", "no"].into_iter().any(|value| taken_asked(Some(value))));
    }

    struct Random(u64);

    impl Random {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    struct Object {
        start: usize,
        end: usize,
        pages: Pages,
        card: Mutex<Vec<u8>>,
        partial: AtomicUsize,
    }

    impl Object {
        fn new(start: usize, end: usize) -> Object {
            Object {
                start,
                end,
                pages: Pages::new(&OBJECTS),
                card: Mutex::new(vec![0; end - start]),
                partial: AtomicUsize::new(0),
            }
        }

        fn title(&self, from: usize, to: usize) -> Vec<u8> {
            (from..to).map(|at| unsafe { AtomicU8::from_ptr(at as *mut u8) }.load(Ordering::Relaxed)).collect()
        }

        fn put(&self, from: usize, bytes: &[u8]) {
            let at = from - self.start;
            self.card.lock().unwrap()[at..at + bytes.len()].copy_from_slice(bytes);
        }

        fn send(&self, pieces: &[(usize, usize)]) {
            let upload: Vec<u8> = pieces.iter().flat_map(|&(from, to)| self.title(from, to)).collect();
            for run in runs(0, 0, upload.len() as u64, &parts(pieces, self.start)) {
                self.put(self.start + run.at as usize, &upload[run.offset as usize..(run.offset + run.len) as usize]);
            }
        }

        fn close(&self, sends: bool) -> Went {
            let went = self.pages.close(
                self.start,
                self.end,
                Asks::Now,
                || {
                    if sends {
                        self.send(&[(self.start, self.end)]);
                    }
                    sends
                },
                |pieces, bytes| {
                    assert_eq!(pieces.iter().map(|&(a, b)| b - a).sum::<usize>() as u64, bytes);
                    if sends {
                        self.send(pieces);
                    }
                    sends
                },
            );
            self.partial.fetch_add(usize::from(matches!(went, Went::Pieces(_))), Ordering::Relaxed);
            went
        }

        fn settled(&self) -> Went {
            loop {
                let went = self.close(true);
                if !matches!(went, Went::Whole(Whole::Busy, _)) {
                    return went;
                }
            }
        }

        fn differs(&self) -> Option<usize> {
            let title = self.title(self.start, self.end);
            title.iter().zip(self.card.lock().unwrap().iter()).position(|(a, b)| a != b)
        }
    }

    fn unseen(memory: &Watched, offset: usize, value: u8) {
        use windows_sys::Win32::System::Memory::ResetWriteWatch;
        memory.write(offset, value);
        let page = (memory.at + offset) & !(PAGE - 1);
        assert_eq!(unsafe { ResetWriteWatch(page as *const _, PAGE) }, 0);
        changed_unseen(memory.at + offset, 1);
    }

    #[test]
    fn a_card_sent_the_written_pages_alone_holds_title_memory() {
        let memory = Watched::new(640 << 10);
        let shared = memory.at + (300 << 10) + 0x230;
        let objects = [
            Object::new(memory.at + 0x40, shared),
            Object::new(shared, memory.at + memory.len - 0x1010),
        ];
        let mut random = Random(0x9e37_79b9_7f4a_7c15);
        let mut out = Vec::new();
        for round in 0..1_500 {
            for _ in 0..random.below(10) {
                memory.write(random.below(memory.len), random.below(256) as u8);
            }
            match random.below(8) {
                0 => {
                    ask_once(&[(memory.at, shared), (shared, memory.at + memory.len)]);
                    ask_once_end();
                }
                1 => {
                    writes_into(memory.at, memory.at + memory.len, &mut out);
                }
                2 => unseen(&memory, random.below(memory.len), random.below(256) as u8),
                _ => {}
            }
            let object = &objects[random.below(2)];
            let sends = random.below(16) != 0;
            object.close(sends);
            if sends {
                assert_eq!(object.differs(), None, "round {round}: the card's byte differs from title memory's");
            }
        }
        for object in &objects {
            object.close(true);
            assert_eq!(object.differs(), None);
            let partial = object.partial.load(Ordering::Relaxed);
            assert!(partial > 100, "only {partial} closes sent pages alone");
        }
    }

    struct Ends<'a>(&'a AtomicBool);

    impl Drop for Ends<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    #[test]
    fn a_write_that_lands_during_a_close_goes_up_with_a_later_one() {
        let memory = Watched::new(1 << 20);
        let object = Object::new(memory.at + 0x10, memory.at + memory.len - 0x20);
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut random = Random(0x2545_f491_4f6c_dd1d);
                while !done.load(Ordering::Relaxed) {
                    let within = if random.below(8) == 0 { memory.len } else { 16 * PAGE };
                    memory.write(random.below(within), random.below(256) as u8);
                    for _ in 0..500 {
                        std::hint::spin_loop();
                    }
                }
            });
            let _ends = Ends(&done);
            for _ in 0..1_000_000 {
                object.close(true);
                if object.partial.load(Ordering::Relaxed) == 600 {
                    break;
                }
            }
        });
        object.close(true);
        assert_eq!(object.differs(), None);
        let partial = object.partial.load(Ordering::Relaxed);
        assert!(partial >= 600, "only {partial} closes sent pages alone");
    }

    #[test]
    fn a_whole_upload_and_the_pages_sent_after_it_never_cross() {
        let memory = Watched::new(256 << 10);
        let object = Object::new(memory.at, memory.at + memory.len);
        object.settled();
        for round in 0..40u8 {
            let read = AtomicBool::new(false);
            std::thread::scope(|s| {
                s.spawn(|| {
                    let _ends = Ends(&read);
                    for page in 0..memory.len / PAGE * 3 / 4 {
                        memory.write(page * PAGE, round.wrapping_add(1));
                    }
                    object.pages.close(
                        object.start,
                        object.end,
                        Asks::Now,
                        || {
                            let bytes = object.title(object.start, object.end);
                            read.store(true, Ordering::Release);
                            std::thread::sleep(Duration::from_millis(2));
                            object.put(object.start, &bytes);
                            true
                        },
                        |_, _| panic!("most of the object was written"),
                    );
                });
                while !read.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
                memory.write(memory.len - 1 - 5 * PAGE, round ^ 0xa5);
                object.close(true);
            });
            assert_eq!(object.differs(), None, "round {round}: a page sent after a whole upload was lost");
        }
    }

    #[test]
    fn what_did_not_go_up_goes_up_whole_at_the_next_close() {
        let memory = Watched::new(256 << 10);
        let object = Object::new(memory.at, memory.at + memory.len);
        assert_eq!(object.settled().bytes(), memory.len);
        memory.write(7 * PAGE, 1);
        assert_eq!(object.close(false).bytes(), memory.len);
        memory.write(9 * PAGE, 2);
        assert_eq!(object.settled(), Went::Whole(Whole::First, memory.len), "nothing known of the copy");
        assert_eq!(object.differs(), None);
        memory.write(11 * PAGE, 3);
        assert_eq!(object.settled(), Went::Pieces(PAGE));
        assert_eq!(object.settled(), Went::Nothing);
        assert_eq!(object.differs(), None);
    }

    fn settled(known: &mut Known, start: usize, end: usize, pieces: &mut Pieces) -> Due {
        loop {
            let held = known.held;
            let due = known.due(start, end, false, pieces);
            match due {
                Due::Whole(Whole::Busy, _) => known.held = held,
                Due::Whole(_, asked) => {
                    known.held = asked;
                    return due;
                }
                Due::Pieces(asked) => {
                    known.held = Some(asked);
                    return due;
                }
                Due::Nothing => return due,
            }
        }
    }

    #[test]
    fn an_object_always_written_whole_is_asked_about_less_and_less() {
        let memory = Watched::new(256 << 10);
        let mut known = Known::default();
        let mut pieces = Vec::new();
        let mut whys = |n: usize, write: &dyn Fn()| {
            (0..n)
                .map(|_| {
                    write();
                    match settled(&mut known, memory.at, memory.at + memory.len, &mut pieces) {
                        Due::Whole(why, _) => Some(why),
                        _ => None,
                    }
                })
                .collect::<Vec<_>>()
        };
        let all = || (0..memory.len / PAGE).for_each(|page| memory.write(page * PAGE, 1));
        let expected: Vec<Option<Whole>> = [
            &[Whole::First, Whole::Mostly, Whole::Mostly][..],
            &[Whole::Resting; 2],
            &[Whole::First, Whole::Mostly],
            &[Whole::Resting; 6],
            &[Whole::First, Whole::Mostly],
            &[Whole::Resting; 14],
        ]
        .concat()
        .into_iter()
        .map(Some)
        .collect();
        assert_eq!(whys(expected.len(), &all), expected);
        assert_eq!(whys(1, &|| ()), [Some(Whole::First)]);
        assert_eq!(whys(2, &|| memory.write(3 * PAGE, 2)), [None, None]);
        assert_eq!(whys(2, &all), [Some(Whole::Mostly), Some(Whole::Mostly)], "measured afresh");
    }

    #[test]
    fn memory_without_a_watch_or_with_late_reads_always_goes_whole() {
        let plain = vec![0u8; 256 << 10];
        let mut known = Known::default();
        let mut pieces = Vec::new();
        let (start, end) = (plain.as_ptr() as usize, plain.as_ptr() as usize + plain.len());
        for _ in 0..3 {
            assert_eq!(settled(&mut known, start, end, &mut pieces), Due::Whole(Whole::Unwatched, None));
        }
        let memory = Watched::new(256 << 10);
        let mut known = Known { held: Some(1), ..Known::default() };
        for _ in 0..3 {
            let due = known.due(memory.at, memory.at + memory.len, true, &mut pieces);
            assert_eq!(due, Due::Whole(Whole::ReadLate, None));
        }
    }

    #[test]
    fn an_object_out_of_its_class_goes_whole() {
        let memory = Watched::new(256 << 10);
        let object = Object::new(memory.at, memory.at + memory.len);
        assert_eq!(object.settled(), Went::Whole(Whole::First, memory.len));
        assert_eq!(object.settled(), Went::Nothing);
        let went = object.pages.close(object.start, object.end, Asks::NoMore, || true, |_, _| unreachable!());
        assert_eq!(went, Went::Whole(Whole::Left, memory.len));
        assert_eq!(object.pages.known().held, None);
    }

    #[test]
    fn a_turn_without_the_pages_goes_whole_and_the_next_one_still_knows_them() {
        let memory = Watched::new(256 << 10);
        let object = Object::new(memory.at, memory.at + memory.len);
        assert_eq!(object.settled(), Went::Whole(Whole::First, memory.len));
        memory.write(3 * PAGE, 7);
        let whole = || {
            object.send(&[(object.start, object.end)]);
            true
        };
        let went = object.pages.close(object.start, object.end, Asks::NotThisTurn, whole, |_, _| unreachable!());
        assert_eq!(went, Went::Whole(Whole::OtherTurn, memory.len));
        assert_eq!(object.differs(), None);
        memory.write(9 * PAGE, 8);
        assert_ne!(object.differs(), None);
        assert!(matches!(object.settled(), Went::Pieces(bytes) if bytes < memory.len));
        assert_eq!(object.differs(), None);
        assert_eq!(object.settled(), Went::Nothing);
    }

    #[test]
    fn pieces_near_each_other_go_as_one_and_never_too_many() {
        let mut random = Random(0x1234_5678_9abc_def1);
        for _ in 0..200 {
            let mut pieces: Pieces = (0..random.below(400))
                .map(|_| {
                    let at = random.below(8 << 20) & !(PAGE - 1);
                    (at, at + PAGE * (1 + random.below(3)))
                })
                .collect();
            let given = pieces.clone();
            join(&mut pieces);
            assert!(pieces.len() <= PIECES_MOST);
            assert!(pieces.windows(2).all(|w| w[0].1 + NEAR < w[1].0));
            assert!(given.iter().all(|&(a, b)| pieces.iter().any(|&(from, to)| from <= a && b <= to)));
        }
        let mut apart = vec![(0, PAGE), (3 * PAGE, 4 * PAGE), (200 << 10, 204 << 10)];
        join(&mut apart);
        assert_eq!(apart, [(0, 4 * PAGE), (200 << 10, 204 << 10)]);
    }

    #[test]
    fn each_run_of_a_send_follows_the_one_before_it_in_the_upload() {
        let of = |parts: &[(u64, u64)], len| runs(0x100, 0x40, len, parts).collect::<Vec<_>>();
        assert_eq!(of(&[], 0x5000), [Run { at: 0x100, offset: 0x40, len: 0x5000 }]);
        let parts = parts(&[(0x7000, 0x8000), (0xa000, 0xc000), (0xf000, 0xf800)], 0x7000);
        assert_eq!(
            of(&parts, 0x3800),
            [
                Run { at: 0x100, offset: 0x40, len: 0x1000 },
                Run { at: 0x3100, offset: 0x1040, len: 0x2000 },
                Run { at: 0x8100, offset: 0x3040, len: 0x800 },
            ]
        );
    }

    #[test]
    fn small_objects_always_go_whole() {
        assert!(Pages::of(LEAST).is_none());
        if on() {
            assert!(Pages::of(LEAST + 1).is_some());
        }
    }
}
