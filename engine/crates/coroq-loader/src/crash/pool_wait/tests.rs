// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicU64;

use windows_sys::Win32::Foundation::EXCEPTION_BREAKPOINT;
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    RemoveVectoredExceptionHandler,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, VirtualAlloc, VirtualFree,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use super::*;

const PAGE: usize = 0x1000;
const ROOM: usize = 0x77a_f000;
const FREE: u64 = 0xffff_ffff_0000_0000;
const HEAP: u64 = 0x2_0000_0000;
const SHORT: Most = Most { set_up: Duration::from_millis(40), full: Duration::from_millis(40) };
const LONG: Most = Most { set_up: Duration::from_secs(20), full: Duration::from_secs(20) };
const LATER: Duration = Duration::from_millis(30);

struct Image(usize);

impl Image {
    fn empty() -> Self {
        let base = unsafe { VirtualAlloc(std::ptr::null(), ROOM, MEM_RESERVE, PAGE_NOACCESS) } as usize;
        assert_ne!(base, 0);
        let image = Self(base);
        for page in [TAKE_FN, TOP_STOP.0, BOTTOM_STOP.0, RELEASE_FN, CURSORS] {
            image.commit(page, 1);
        }
        image.word(LOCK).store(FREE, Ordering::Release);
        image
    }

    fn new() -> Self {
        let image = Self::empty();
        image.put(TOP_STOP.0, &TOP_STOP.1);
        image.put(BOTTOM_STOP.0, &BOTTOM_STOP.1);
        image.put(FIGURES_READ.0, &FIGURES_READ.1);
        image.put(CURSOR_READ.0, &CURSOR_READ.1);
        image.jump(TAKE_FN, take);
        image.jump(RELEASE_FN, release);
        image
    }

    fn commit(&self, at: usize, len: usize) {
        let first = at & !(PAGE - 1);
        let len = (at + len).next_multiple_of(PAGE) - first;
        let held = unsafe { VirtualAlloc((self.0 + first) as *const _, len, MEM_COMMIT, PAGE_EXECUTE_READWRITE) };
        assert!(!held.is_null());
    }

    fn put(&self, at: usize, bytes: &[u8]) {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), (self.0 + at) as *mut u8, bytes.len()) };
    }

    fn jump(&self, at: usize, to: extern "system" fn(usize)) {
        self.put(at, &[&[0xff, 0x25, 0, 0, 0, 0][..], &(to as usize as u64).to_le_bytes()].concat());
    }

    fn word(&self, at: usize) -> &AtomicU64 {
        unsafe { AtomicU64::from_ptr((self.0 + at) as *mut u64) }
    }

    fn half(&self, at: usize) -> &AtomicU32 {
        unsafe { AtomicU32::from_ptr((self.0 + at) as *mut u32) }
    }

    fn cursor(&self, pool: usize, bottom: u32, top: u32) {
        self.word(CURSORS + pool * 8).store(u64::from(top) << 32 | u64::from(bottom), Ordering::Release);
    }

    fn bases(&self, pool: usize, offset: u32) {
        self.word(BASES + pool * 8).store(HEAP + u64::from(offset), Ordering::Release);
        self.half(OFFSETS + pool * 4).store(offset, Ordering::Release);
        self.word(FIRST_BASES + pool * BASES_OF_A_POOL * 8).store(HEAP + u64::from(offset), Ordering::Release);
    }

    fn lock(&self) -> (u64, u32) {
        (self.word(LOCK).load(Ordering::Acquire), self.half(LOCK + LOCK_DEPTH).load(Ordering::Acquire))
    }

    fn stop(&self, end: End) -> usize {
        self.0 + STOP_AT + if end == End::Top { TOP_STOP.0 } else { BOTTOM_STOP.0 }
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        unsafe { VirtualFree(self.0 as *mut _, 0, MEM_RELEASE) };
    }
}

fn me() -> u32 {
    unsafe { GetCurrentThreadId() }
}

fn taken(lock: usize) -> bool {
    let word = unsafe { AtomicU64::from_ptr(lock as *mut u64) };
    let free = word.compare_exchange(FREE, u64::from(me()) << 32 | 1, Ordering::AcqRel, Ordering::Acquire).is_ok();
    if free {
        unsafe { AtomicU32::from_ptr((lock + LOCK_DEPTH) as *mut u32) }.store(1, Ordering::Release);
    }
    free
}

extern "system" fn take(lock: usize) {
    while !taken(lock) {
        std::thread::yield_now();
    }
}

extern "system" fn release(lock: usize) {
    let word = unsafe { AtomicU64::from_ptr(lock as *mut u64) };
    assert_eq!((word.load(Ordering::Acquire) >> 32) as u32, me());
    unsafe { AtomicU32::from_ptr((lock + LOCK_DEPTH) as *mut u32) }.store(0, Ordering::Release);
    word.store(FREE, Ordering::Release);
}

#[repr(align(16))]
struct Frame([u64; 8]);

fn stopped(image: &Image, end: End, pool: usize, size: u32, frame: &mut Frame) -> CONTEXT {
    let cursor = image.word(CURSORS + pool * 8).load(Ordering::Acquire);
    frame.0[SIZE_ON_STACK / 8] = 0x5555_5555_0000_0000 | u64::from(size);
    let mut ctx: CONTEXT = unsafe { std::mem::zeroed() };
    ctx.Rip = image.stop(end) as u64;
    ctx.Rsp = frame.0.as_ptr() as u64;
    ctx.Rdi = 0x10;
    ctx.R12 = pool as u64;
    ctx.R14 = cursor;
    ctx.Rbp = if end == End::Top { (image.0 + LOCK) as u64 } else { cursor >> 32 };
    (ctx.Rax, ctx.Rbx, ctx.Rcx, ctx.Rdx, ctx.R8) = (0x11, 0x22, 0x33, 0x44, 0x55);
    take(image.0 + LOCK);
    ctx
}

fn same(a: &CONTEXT, b: &CONTEXT) -> bool {
    let bytes = |c: &CONTEXT| unsafe {
        std::slice::from_raw_parts((c as *const CONTEXT).cast::<u8>(), size_of::<CONTEXT>()).to_vec()
    };
    bytes(a) == bytes(b)
}

fn starts_again(image: &Image, end: End, before: &CONTEXT, after: &CONTEXT) {
    assert_eq!(after.Rip, (image.0 + FIGURES_READ.0) as u64);
    assert_eq!((after.Rbx, after.Rdx, after.R8), (before.Rdi, 0, 1));
    assert_eq!(after.Rbp as u8 != 0, end == End::Top);
    assert_eq!((after.Rsp, after.Rdi, after.R12), (before.Rsp, before.Rdi, before.R12));
    assert_eq!(image.lock().0, FREE, "the title's lock is still taken");
}

fn asked_before_the_set_up(end: End, pool: usize) {
    let image = Image::new();
    let mut frame = Frame([0; 8]);
    let before = stopped(&image, end, pool, 0x100, &mut frame);
    let mut ctx = before;
    std::thread::scope(|threads| {
        threads.spawn(|| {
            std::thread::sleep(LATER);
            image.cursor(pool, 0, 0x4000);
            image.bases(pool, 0x80);
        });
        let found = resume_within(image.0, end, &mut ctx, Some(me()), LONG);
        assert!(matches!(found, Found::SetUp { .. }), "{found:?}");
    });
    starts_again(&image, end, &before, &ctx);
}

#[test]
fn a_request_from_the_top_before_the_set_up_starts_again() {
    asked_before_the_set_up(End::Top, 1);
}

#[test]
fn a_request_from_the_bottom_before_the_set_up_starts_again() {
    asked_before_the_set_up(End::Bottom, 0);
}

#[test]
fn a_base_that_comes_after_the_cursor_is_waited_for_and_named() {
    let image = Image::new();
    let mut frame = Frame([0; 8]);
    let before = stopped(&image, End::Top, 4, 0x100, &mut frame);
    let mut ctx = before;
    image.cursor(4, 0, 0x4000);
    let base_at_the_end = std::thread::scope(|threads| {
        threads.spawn(|| {
            std::thread::sleep(LATER);
            image.bases(4, 0x80);
        });
        let found = resume_within(image.0, End::Top, &mut ctx, Some(me()), LONG);
        let base = image.word(BASES + 4 * 8).load(Ordering::Acquire);
        assert!(matches!(found, Found::SetUp { last: [false, base, first] } if base || first), "{found:?}");
        base
    });
    assert_eq!(base_at_the_end, HEAP + 0x80);
    starts_again(&image, End::Top, &before, &ctx);
    assert_eq!(names([true, true, true]), "cursor, base, first base");
    assert_eq!(names([false, true, false]), "base");
    assert_eq!(names([false; 3]), "nothing");
}

#[test]
fn another_thread_can_take_the_title_s_lock_while_one_waits() {
    let image = Image::new();
    let mut frame = Frame([0; 8]);
    let mut ctx = stopped(&image, End::Top, 1, 0x100, &mut frame);
    std::thread::scope(|threads| {
        let other = threads.spawn(|| {
            let started = Instant::now();
            let got = loop {
                if taken(image.0 + LOCK) {
                    break true;
                }
                if started.elapsed() > Duration::from_secs(2) {
                    break false;
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            if got {
                release(image.0 + LOCK);
            }
            image.cursor(1, 0, 0x4000);
            image.bases(1, 0x80);
            got
        });
        assert!(resume_within(image.0, End::Top, &mut ctx, Some(me()), LONG).goes_on());
        assert!(other.join().unwrap(), "the title's lock was held during the wait");
    });
}

#[test]
fn a_full_pool_is_looked_at_again_until_there_is_room() {
    for end in [End::Top, End::Bottom] {
        let image = Image::new();
        image.cursor(2, 0x3f80, 0x4000);
        image.bases(2, 0x80);
        let mut frame = Frame([0; 8]);
        let before = stopped(&image, end, 2, 0x100, &mut frame);
        let mut ctx = before;
        std::thread::scope(|threads| {
            threads.spawn(|| {
                std::thread::sleep(LATER);
                image.cursor(2, 0, 0x4000);
            });
            let started = Instant::now();
            assert_eq!(resume_within(image.0, end, &mut ctx, Some(me()), LONG), Found::Room);
            assert!(started.elapsed() >= LATER / 2);
        });
        starts_again(&image, end, &before, &ctx);
    }
}

#[test]
fn when_nothing_helps_the_stop_stands_and_nothing_is_changed() {
    let stands = |image: &Image, end: End, pool: usize, thread: Option<u32>, expected: Found| {
        let mut frame = Frame([0; 8]);
        let before = stopped(image, end, pool, 0x100, &mut frame);
        let (mut ctx, lock) = (before, image.lock());
        let started = Instant::now();
        assert_eq!(resume_within(image.0, end, &mut ctx, thread, SHORT), expected);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(same(&before, &ctx), "{expected:?}");
        assert_eq!(image.lock(), lock, "{expected:?}");
        assert_eq!(lock, (u64::from(me()) << 32 | 1, 1));
        release(image.0 + LOCK);
    };
    for end in [End::Top, End::Bottom] {
        let image = Image::new();
        stands(&image, end, 1, Some(me()), Found::NeverSetUp { missing: [true; 3] });
        image.cursor(1, 0, 0x4000);
        stands(&image, end, 1, Some(me()), Found::NeverSetUp { missing: [false, true, true] });
        image.bases(1, 0x80);
        image.cursor(1, 0x3f80, 0x4000);
        stands(&image, end, 1, Some(me()), Found::StillFull);
        stands(&image, end, POOLS, Some(me()), Found::Unreadable);
        stands(&image, end, 1, None, Found::LockNotHeld);
        stands(&image, end, 1, Some(me() ^ 4), Found::LockNotHeld);
        for (at, code) in [(TOP_STOP.0, 13), (BOTTOM_STOP.0, 17), (FIGURES_READ.0, 0), (CURSOR_READ.0, 10)] {
            let byte = unsafe { &mut *((image.0 + at + code) as *mut u8) };
            *byte ^= 1;
            stands(&image, end, 1, Some(me()), Found::OtherCode);
            *byte ^= 1;
        }
    }
}

#[test]
fn a_request_the_title_keeps_refusing_is_left_to_its_stop() {
    let image = Image::new();
    image.bases(1, 0x80);
    let mut frame = Frame([0; 8]);
    let mut again = |size: u32, bottom: u32| {
        image.cursor(1, bottom, 0x4000);
        let before = stopped(&image, End::Top, 1, size, &mut frame);
        let mut ctx = before;
        let found = resume_within(image.0, End::Top, &mut ctx, Some(me()), LONG);
        assert_eq!(same(&before, &ctx), !found.goes_on());
        assert_eq!(image.lock().1, u32::from(!found.goes_on()));
        if !found.goes_on() {
            release(image.0 + LOCK);
        }
        found
    };
    for _ in 0..RETURNS {
        assert_eq!(again(0x100, 0), Found::Room);
    }
    assert_eq!(again(0x100, 0), Found::Refused);
    assert_eq!(again(0x100, 0), Found::Refused);
    assert_eq!(again(0x180, 0), Found::Room);
    for overtaken in 1..50 {
        assert_eq!(again(0x180, overtaken * 0x10), Found::Room);
    }
    assert_eq!(again(0x180, 49 * 0x10), Found::Room);
    for _ in 1..RETURNS {
        assert_eq!(again(0x180, 0x20), Found::Room);
    }
    assert_eq!(again(0x180, 0x20), Found::Refused);
}

#[test]
fn a_lock_taken_twice_or_by_another_is_left_alone() {
    let image = Image::new();
    image.cursor(1, 0, 0x4000);
    image.bases(1, 0x80);
    let mut frame = Frame([0; 8]);
    let before = stopped(&image, End::Top, 1, 0x100, &mut frame);
    let mut ctx = before;
    image.half(LOCK + LOCK_DEPTH).store(2, Ordering::Release);
    let lock = image.lock();
    assert_eq!(resume_within(image.0, End::Top, &mut ctx, Some(me()), SHORT), Found::LockNotHeld);
    assert!(same(&before, &ctx));
    assert_eq!(image.lock(), lock);
    image.word(LOCK).store(FREE, Ordering::Release);
    image.half(LOCK + LOCK_DEPTH).store(0, Ordering::Release);
    assert_eq!(resume_within(image.0, End::Top, &mut ctx, Some(me()), SHORT), Found::LockNotHeld);
    assert!(same(&before, &ctx));
    assert_eq!(image.lock(), (FREE, 0));
}

#[test]
fn only_the_two_stops_of_that_image_are_answered() {
    let base = 0x7ff8_0000_0000usize;
    assert_eq!(end_at(base, base + 0x3_1f50), Some(End::Top));
    assert_eq!(end_at(base, base + 0x3_202c), Some(End::Bottom));
    for other in [0, 4, 0x3_1f4b, 0x3_1f51, 0x3_2027, 0x3_202d, 0x13_1f50] {
        assert_eq!(end_at(base, base + other), None, "{other:#x}");
    }
    assert_eq!(end_at(0, 0x3_1f50), None);
    assert_eq!(end_at(base, base - 1), None);
}

#[test]
fn the_guarded_code_reaches_the_lock_the_figures_and_the_two_stops() {
    let aim = |at: usize, code: &[u8]| {
        (at + code.len()).wrapping_add_signed(i32::from_le_bytes(*code.last_chunk::<4>().unwrap()) as isize)
    };
    let (top, bottom) = (&TOP_STOP.1, &BOTTOM_STOP.1);
    assert_eq!((top[STOP_AT], bottom[STOP_AT]), (0xcc, 0xcc));
    for (at, code) in [(TOP_STOP.0, &top[..]), (BOTTOM_STOP.0, &bottom[..])] {
        assert_eq!((code[0], code[code.len() - 5]), (0xe8, 0xe8));
        assert_eq!(aim(at, &code[..STOP_AT]), TAKE_FN);
        assert_eq!(aim(at, code), RELEASE_FN);
    }
    assert_eq!(aim(BOTTOM_STOP.0, &bottom[..STOP_AT + 8]), LOCK);
    assert_eq!(aim(FIGURES_READ.0, &FIGURES_READ.1), OFFSETS);
    assert_eq!(aim(CURSOR_READ.0, &CURSOR_READ.1[..7]), CURSORS);
}

#[test]
fn what_fits_is_found_as_by_trying_every_place() {
    for step in [1u64, 16, 48, 96, 256] {
        let pools = [(0u32, 0u32, 0x400u32), (0x80, 0x35, 0x400), (0x90, 0x101, 0x3c1), (0x10, 0x3ff, 0x400)];
        for (offset, bottom, top) in pools {
            for size in [1u32, 0x30, 0x80, 0x2c1, 0x380, 0x400, 0x500] {
                let figures = Figures {
                    offset,
                    base: HEAP + 0x1000 + u64::from(offset),
                    first: HEAP + u64::from(offset),
                    cursor: u64::from(top) << 32 | u64::from(bottom),
                };
                let aligned = |place: &i64| (*place + i64::from(offset) + 0x1000).rem_euclid(step as i64) == 0;
                let start = (i64::from(top) - i64::from(size)) & !0x7f;
                let from_the_top = (i64::from(bottom)..=start).rev().any(|place| aligned(&place));
                let last = i64::from(top) - i64::from(size);
                let from_the_bottom = (i64::from(bottom)..=last).any(|place| aligned(&place));
                for (end, fits) in [(End::Top, from_the_top), (End::Bottom, from_the_bottom)] {
                    let look = figures.look(&Ask { pool: 0, size, step, end });
                    let expected = if fits { Look::Fits } else { Look::Full };
                    assert_eq!(look, expected, "{end:?} {step} {offset:#x} {size:#x} {bottom:#x}..{top:#x}");
                }
            }
        }
    }
}

#[test]
fn a_request_waits_for_the_three_figures_and_a_pool_given_up_is_waited_for_no_more() {
    let image = Image::new();
    let figures = |pool: usize| {
        [CURSORS + pool * 8, BASES + pool * 8, FIRST_BASES + pool * BASES_OF_A_POOL * 8].map(|at| image.0 + at)
    };
    std::thread::scope(|threads| {
        threads.spawn(|| {
            std::thread::sleep(LATER);
            image.cursor(3, 0, 0x4000);
            std::thread::sleep(LATER);
            image.bases(3, 0x80);
        });
        unsafe { SetLastError(0x1234_5678) };
        assert!(wait_for_frame_pool(3, false, figures(3), LONG.set_up));
        assert_eq!(unsafe { GetLastError() }, 0x1234_5678);
        assert_ne!(image.word(figures(3)[2] - image.0).load(Ordering::Acquire), 0);
    });
    assert_eq!(image.lock(), (FREE, 0));
    let timed = |most: Duration| {
        let started = Instant::now();
        (wait_for_frame_pool(5, true, figures(5), most), started.elapsed())
    };
    image.cursor(5, 0, 0x4000);
    let (there, waited) = timed(SHORT.set_up);
    assert!(!there && waited >= SHORT.set_up);
    let (there, waited) = timed(LONG.set_up);
    assert!(!there && waited < LONG.set_up / 4, "{waited:?}");
    assert_eq!((patience(5, LONG.set_up), patience(3, LONG.set_up)), (Duration::ZERO, LONG.set_up));
    assert_eq!(patience(1 << 40, LONG.set_up), LONG.set_up);
    image.bases(5, 0x80);
    assert!(timed(LONG.set_up).0);
}

const ALLOC_FN: usize = 0x3_1e30;
const LEAVE: usize = 0x3_20cb;
const SWAP_FN: usize = 0x1f_4510;
const STRIDES: usize = 0x620_85c0;
const TLS_INDEX: usize = 0x6e0_8b2c;
const LOCK_ONCE: usize = 0x77a_e4c8;
const ALIGN_FNS: usize = 0x55b_0890;

type Alloc = extern "system" fn(u64, u64, u64, u64, u64) -> u64;

static RETAIL: AtomicUsize = AtomicUsize::new(0);
static STOPS: AtomicU32 = AtomicU32::new(0);
static COMPARED: AtomicUsize = AtomicUsize::new(0);
static REFUSED: std::sync::Mutex<Option<(End, Ask)>> = std::sync::Mutex::new(None);

fn retail() -> Option<(Image, Alloc)> {
    let file = std::fs::read(std::env::var_os("COROQ_NATIVE_JOBS_TEST_IMAGE")?).unwrap();
    let info = coroq_image::Image::parse(&file).unwrap();
    let image = Image::empty();
    for page in [ALLOC_FN, BOTTOM_STOP.0, RELEASE_FN, SWAP_FN, ALIGN_FNS, STRIDES].map(|at| at & !(PAGE - 1)) {
        let section = info.sections.iter().find(|s| (s.rva..s.rva + s.file_size).contains(&(page as u32))).unwrap();
        image.commit(page, PAGE);
        image.put(page, &file[section.file_offset as usize + page - section.rva as usize..][..PAGE]);
    }
    image.commit(TLS_INDEX, 4);
    image.half(LOCK_ONCE).store(i32::MIN as u32, Ordering::Release);
    image.jump(TAKE_FN, take);
    assert!(matches_image(image.0));
    let alloc = unsafe { std::mem::transmute::<usize, Alloc>(image.0 + ALLOC_FN) };
    Some((image, alloc))
}

unsafe extern "system" fn at_a_compared_stop(info: *mut EXCEPTION_POINTERS) -> i32 {
    let (record, ctx) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    let base = COMPARED.load(Ordering::Acquire);
    let Some(end) = end_at(base, record.ExceptionAddress as usize) else { return EXCEPTION_CONTINUE_SEARCH };
    *REFUSED.lock().unwrap() = Ask::of(ctx, end).map(|ask| (end, ask));
    unsafe { of_the_title(base, RELEASE_FN) };
    ctx.Rip = (base + LEAVE) as u64;
    EXCEPTION_CONTINUE_EXECUTION
}

#[test]
#[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE pointing at the retail image"]
fn what_fits_is_what_the_title_s_own_code_takes() {
    let Some((image, alloc)) = retail() else { return };
    COMPARED.store(image.0, Ordering::Release);
    let handler = unsafe { AddVectoredExceptionHandler(1, Some(at_a_compared_stop)) };
    let strides: Vec<u64> = (0..11).map(|class| image.word(STRIDES + class * 8).load(Ordering::Acquire)).collect();
    assert_eq!(strides, [16, 16, 16, 16, 16, 16, 16, 16, 32, 48, 64]);
    let lcm = |a: u64, b: u64| (1..=b).map(|times| a * times).find(|all| all.is_multiple_of(b)).unwrap();
    let small = [0, 1, 0x30, 0x7f, 0x80, 0x2c1, 0x3f80, 0x3fff, 0x4000, 0x4001];
    let sizes = small.into_iter().chain([0x7fff_ffff, 0x8000_0000, 0xffff_ff80, u32::MAX]);
    let cursors = [
        (0, 0x4000),
        (0, 0x3fc1),
        (1, 0x4000),
        (0x35, 0x4000),
        (0x80, 0x4080),
        (0x3e00, 0x4000),
        (0x3f01, 0x4000),
        (0x3fff, 0x4000),
        (0x4000, 0x4000),
        (0x4001, 0x4000),
        (0x40, 0),
        (0, 0x7fff_ff80),
        (0x7fff_ff00, 0x7fff_ffff),
        (0, 0x8000_0000),
        (0x8000_0000, 0x4000),
    ];
    let (mut taken, mut full, mut wrong) = (0, 0, Vec::new());
    for (class, stride) in [4usize, 8, 9, 10].map(|class| (class, strides[class])) {
        for align in [1u64, 3, 8, 16, 48, 0x80, 0x100, 0x1000] {
            for (offset, buffer) in [(0u32, 0u64), (0x90, 0), (0x1234, 0x8000), (0x80, 0x1_0010)] {
                for (bottom, top) in cursors {
                    for size in sizes.clone() {
                        for end in [End::Top, End::Bottom] {
                            image.bases(2, offset);
                            image.word(BASES + 2 * 8).fetch_add(buffer, Ordering::AcqRel);
                            image.cursor(2, bottom, top);
                            let ask = Ask { pool: 2, size, step: lcm(stride, align), end };
                            let look = Figures::read(image.0, 2).unwrap().look(&ask);
                            *REFUSED.lock().unwrap() = None;
                            alloc(u64::from(size), u64::from(end == End::Top), class as u64, align, 2);
                            let refused = *REFUSED.lock().unwrap();
                            let agreed = match refused {
                                None => look == Look::Fits,
                                Some(stopped) => look == Look::Full && stopped == (end, ask),
                            };
                            *(if refused.is_none() { &mut taken } else { &mut full }) += 1;
                            if !agreed || image.lock().0 != FREE {
                                wrong.push(format!(
                                    "{end:?} class {class} align {align:#x} offset {offset:#x}+{buffer:#x} size \
                                     {size:#x} {bottom:#x}..{top:#x}: {look:?}, stopped {}",
                                    refused.is_some()
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    unsafe { RemoveVectoredExceptionHandler(handler) };
    COMPARED.store(0, Ordering::Release);
    println!("{taken} requests taken by the title's code, {full} refused, {} judged otherwise here", wrong.len());
    assert!(taken > 1000 && full > 1000);
    assert!(wrong.is_empty(), "{}", wrong[..wrong.len().min(40)].join("\n"));
}

unsafe extern "system" fn at_a_stop(info: *mut EXCEPTION_POINTERS) -> i32 {
    let (record, ctx) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    let base = RETAIL.load(Ordering::Acquire);
    let Some(end) = end_at(base, record.ExceptionAddress as usize) else { return EXCEPTION_CONTINUE_SEARCH };
    assert_eq!(record.ExceptionCode, EXCEPTION_BREAKPOINT);
    STOPS.fetch_add(1, Ordering::AcqRel);
    let found = resume_within(base, end, ctx, Some(me()), LONG);
    if found.goes_on() { EXCEPTION_CONTINUE_EXECUTION } else { EXCEPTION_CONTINUE_SEARCH }
}

#[test]
#[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE pointing at the retail image"]
fn the_title_s_own_code_gives_a_place_once_the_pool_is_there() {
    let Some((image, alloc)) = retail() else { return };
    RETAIL.store(image.0, Ordering::Release);
    let handler = unsafe { AddVectoredExceptionHandler(1, Some(at_a_stop)) };
    const SIZE: u32 = 0x100;
    const TOP: u32 = 0x4000;
    let mut wrong = Vec::new();
    for (pool, offset) in [(0usize, 0u32), (1, 0x80), (3, 0x90), (4, 0x100)] {
        for (class, stride) in [(4u64, 16u64), (9, 48)] {
            for (end, reverse) in [(End::Top, 1u64), (End::Bottom, 0)] {
                for full_first in [false, true] {
                    for at in [BASES + pool * 8, FIRST_BASES + pool * BASES_OF_A_POOL * 8, CURSORS + pool * 8] {
                        image.word(at).store(0, Ordering::Release);
                    }
                    if full_first {
                        image.bases(pool, offset);
                        image.cursor(pool, TOP - 0x80, TOP);
                    }
                    let stops = STOPS.load(Ordering::Acquire);
                    let got = std::thread::scope(|threads| {
                        threads.spawn(|| {
                            std::thread::sleep(LATER);
                            image.cursor(pool, 0, TOP);
                            std::thread::sleep(LATER);
                            image.bases(pool, offset);
                        });
                        alloc(u64::from(SIZE), reverse, class, 1, pool as u64)
                    });
                    let aligned = |place: &u32| (u64::from(offset) + u64::from(*place)).is_multiple_of(stride);
                    let place = match end {
                        End::Top => (0..=(TOP - SIZE) & !0x7f).rev().find(aligned),
                        End::Bottom => (0..TOP).find(aligned),
                    };
                    let expected = HEAP + u64::from(offset) + u64::from(place.unwrap());
                    let stopped = STOPS.load(Ordering::Acquire) != stops;
                    if got != expected || image.lock().0 != FREE || !stopped {
                        wrong.push(format!(
                            "pool {pool} class {class} {end:?} full_first={full_first}: got {got:#x}, not \
                             {expected:#x}; lock {:#x?}; stopped {stopped}",
                            image.lock()
                        ));
                        image.word(LOCK).store(FREE, Ordering::Release);
                    }
                }
            }
        }
    }
    unsafe { RemoveVectoredExceptionHandler(handler) };
    RETAIL.store(0, Ordering::Release);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
