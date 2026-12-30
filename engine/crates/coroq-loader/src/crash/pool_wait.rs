// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};

use super::unwind::diagnostic_bytes;

const TOP_STOP: (usize, [u8; 14]) =
    (0x3_1f4b, [0xe8, 0xf0, 0x2b, 0xfd, 0xff, 0xcc, 0x48, 0x89, 0xe9, 0xe8, 0x57, 0xbb, 0xd6, 0x04]);
const BOTTOM_STOP: (usize, [u8; 18]) = (0x3_2027, [
    0xe8, 0x14, 0x2b, 0xfd, 0xff, 0xcc, 0x48, 0x8d, 0x0d, 0x74, 0xc4, 0x77, 0x07, 0xe8, 0x77, 0xba, 0xd6, 0x04,
]);
const STOP_AT: usize = 5;
const FIGURES_READ: (usize, [u8; 7]) = (0x3_1eb2, [0x48, 0x8d, 0x0d, 0xe7, 0xc3, 0x77, 0x07]);
const CURSOR_READ: (usize, [u8; 11]) = (0x3_1ee0, [0x48, 0x8d, 0x05, 0x59, 0xc4, 0x77, 0x07, 0x4e, 0x8b, 0x34, 0xe0]);
const TAKE_FN: usize = 0x4b40;
const RELEASE_FN: usize = 0x4d9_dab0;
const FIRST_BASES: usize = 0x77a_e1d0;
const OFFSETS: usize = 0x77a_e2a0;
const BASES: usize = 0x77a_e310;
const CURSORS: usize = 0x77a_e340;
const LOCK: usize = 0x77a_e4a8;
const LOCK_DEPTH: usize = 0x10;
const THREAD_ID: usize = 0x1454;
const SIZE_ON_STACK: usize = 0x20;
const POOLS: usize = 6;
const BASES_OF_A_POOL: usize = 3;
pub const FRAME_POOL_WAIT: Duration = Duration::from_secs(10);
const FULL_WAIT: Duration = Duration::from_secs(2);
const RETURNS: u32 = 3;
const LINES: u32 = 8;

static IMAGE: AtomicUsize = AtomicUsize::new(0);
static GIVEN_UP: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static SENT_BACK: Cell<Option<SentBack>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct SentBack {
    ask: Ask,
    stack: u64,
    cursor: u64,
    returns: u32,
}

pub(crate) fn register(base: usize, hash: &blake3::Hash) {
    let image = crate::report::assertions::selected(base, hash, None);
    IMAGE.store(image, Ordering::Release);
}

pub(crate) fn forget(base: usize) {
    let _ = IMAGE.compare_exchange(base, 0, Ordering::AcqRel, Ordering::Acquire);
}

#[derive(Clone, Copy)]
struct Most {
    set_up: Duration,
    full: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Top,
    Bottom,
}

type Missing = [bool; 3];

fn names(missing: Missing) -> String {
    let figures = ["cursor", "base", "first base"].into_iter().zip(missing);
    let named: Vec<_> = figures.filter_map(|(name, out)| out.then_some(name)).collect();
    if named.is_empty() { "nothing".to_owned() } else { named.join(", ") }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    SetUp { last: Missing },
    Room,
    NeverSetUp { missing: Missing },
    StillFull,
    Refused,
    LockNotHeld,
    OtherCode,
    Unreadable,
}

impl Found {
    fn goes_on(self) -> bool {
        matches!(self, Self::SetUp { .. } | Self::Room)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Look {
    Missing(Missing),
    Full,
    Fits,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Ask {
    pool: usize,
    size: u32,
    step: u64,
    end: End,
}

impl Ask {
    fn of(ctx: &CONTEXT, end: End) -> Option<Self> {
        let pool = usize::try_from(ctx.R12).ok().filter(|pool| *pool < POOLS)?;
        let size = u32::from_le_bytes(diagnostic_bytes((ctx.Rsp as usize).checked_add(SIZE_ON_STACK)?)?);
        (ctx.Rdi != 0).then_some(Self { pool, size, step: ctx.Rdi, end })
    }
}

struct Figures {
    offset: u32,
    base: u64,
    first: u64,
    cursor: u64,
}

impl Figures {
    fn read(image: usize, pool: usize) -> Option<Self> {
        let word = |at: usize| diagnostic_bytes(image + at).map(u64::from_le_bytes);
        Some(Self {
            offset: diagnostic_bytes(image + OFFSETS + pool * 4).map(u32::from_le_bytes)?,
            base: word(BASES + pool * 8)?,
            first: word(FIRST_BASES + pool * BASES_OF_A_POOL * 8)?,
            cursor: word(CURSORS + pool * 8)?,
        })
    }

    fn look(&self, ask: &Ask) -> Look {
        let missing = [self.cursor == 0, self.base == 0, self.first == 0];
        if missing != Missing::default() {
            return Look::Missing(missing);
        }
        let shift = u64::from(self.offset).wrapping_add(self.base).wrapping_sub(self.first);
        let past = |at: u64| at.wrapping_add(shift) % ask.step;
        let (bottom, top) = (self.cursor as u32, (self.cursor >> 32) as u32);
        let (low, high) = match ask.end {
            End::Top => {
                let at = u64::from(top.wrapping_sub(ask.size) & !0x7f);
                (bottom, at.wrapping_sub(past(at)) as u32)
            }
            End::Bottom => {
                let at = u64::from(bottom);
                let place = at.wrapping_add((ask.step - past(at)) % ask.step);
                ((place as u32).wrapping_add(ask.size), top)
            }
        };
        if low as i32 <= high as i32 { Look::Fits } else { Look::Full }
    }
}

fn end_at(base: usize, address: usize) -> Option<End> {
    let at = address.checked_sub(base).filter(|_| base != 0)?.checked_sub(STOP_AT)?;
    if at == TOP_STOP.0 {
        Some(End::Top)
    } else if at == BOTTOM_STOP.0 {
        Some(End::Bottom)
    } else {
        None
    }
}

fn matches_image(base: usize) -> bool {
    fn holds<const N: usize>(base: usize, (rva, code): (usize, [u8; N])) -> bool {
        diagnostic_bytes(base + rva) == Some(code)
    }
    holds(base, TOP_STOP) && holds(base, BOTTOM_STOP) && holds(base, FIGURES_READ) && holds(base, CURSOR_READ)
}

fn title_thread() -> Option<u32> {
    let block = crate::tls::title_tls_block()?;
    diagnostic_bytes(block.checked_add(THREAD_ID)?).map(u32::from_le_bytes).filter(|id| !matches!(*id, 0 | u32::MAX))
}

fn holds_the_lock(base: usize, thread: Option<u32>) -> bool {
    let owner = diagnostic_bytes(base + LOCK).map(|word| (u64::from_le_bytes(word) >> 32) as u32);
    let depth = diagnostic_bytes(base + LOCK + LOCK_DEPTH).map(u32::from_le_bytes);
    thread.is_some() && owner == thread && depth == Some(1)
}

unsafe fn of_the_title(base: usize, function: usize) {
    let function: extern "system" fn(usize) = unsafe { std::mem::transmute(base + function) };
    function(base + LOCK);
}

pub(super) fn resume(fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let base = IMAGE.load(Ordering::Acquire);
    let Some(end) = end_at(base, fault.ExceptionAddress as usize) else { return false };
    let last = unsafe { GetLastError() };
    let started = Instant::now();
    let most = Most { set_up: patience(ctx.R12, FRAME_POOL_WAIT), full: FULL_WAIT };
    let found = resume_within(base, end, ctx, title_thread(), most);
    give_up(ctx.R12, found);
    tell(found, By::Stop, end, ctx.R12, started.elapsed());
    unsafe { SetLastError(last) };
    found.goes_on()
}

pub fn wait_for_frame_pool(pool: usize, from_the_top: bool, figures: [usize; 3], most: Duration) -> bool {
    let last = unsafe { GetLastError() };
    let started = Instant::now();
    let look = || {
        let mut missing = Missing::default();
        for (out, at) in missing.iter_mut().zip(figures) {
            *out = diagnostic_bytes(at).map(u64::from_le_bytes)? == 0;
        }
        Some(if missing == Missing::default() { Look::Fits } else { Look::Missing(missing) })
    };
    let pool = pool as u64;
    let found = wait(look, true, Most { set_up: patience(pool, most), full: FULL_WAIT });
    give_up(pool, found);
    let end = if from_the_top { End::Top } else { End::Bottom };
    tell(found, By::Request, end, pool, started.elapsed());
    unsafe { SetLastError(last) };
    found.goes_on()
}

fn bit(pool: u64) -> u32 {
    u32::try_from(pool).ok().and_then(|pool| 1u32.checked_shl(pool)).unwrap_or(0)
}

fn patience(pool: u64, most: Duration) -> Duration {
    if GIVEN_UP.load(Ordering::Relaxed) & bit(pool) == 0 { most } else { Duration::ZERO }
}

fn give_up(pool: u64, found: Found) {
    if matches!(found, Found::NeverSetUp { .. }) {
        GIVEN_UP.fetch_or(bit(pool), Ordering::Relaxed);
    }
}

fn resume_within(base: usize, end: End, ctx: &mut CONTEXT, thread: Option<u32>, most: Most) -> Found {
    if !matches_image(base) {
        return Found::OtherCode;
    }
    let Some(ask) = Ask::of(ctx, end) else { return Found::Unreadable };
    if !holds_the_lock(base, thread) {
        return Found::LockNotHeld;
    }
    let returns = match SENT_BACK.get() {
        Some(sent) if sent.ask == ask && sent.stack == ctx.Rsp => sent.returns + u32::from(sent.cursor == ctx.R14),
        _ => 0,
    };
    if returns >= RETURNS {
        return Found::Refused;
    }
    unsafe { of_the_title(base, RELEASE_FN) };
    let mut cursor = 0;
    let look = || {
        let figures = Figures::read(base, ask.pool)?;
        cursor = figures.cursor;
        Some(figures.look(&ask))
    };
    let found = wait(look, ctx.R14 == 0, most);
    if found.goes_on() {
        SENT_BACK.set(Some(SentBack { ask, stack: ctx.Rsp, cursor, returns }));
        (ctx.Rbx, ctx.Rdx, ctx.R8) = (ctx.Rdi, 0, 1);
        ctx.Rbp = u64::from(end == End::Top);
        ctx.Rip = (base + FIGURES_READ.0) as u64;
    } else {
        unsafe { of_the_title(base, TAKE_FN) };
    }
    found
}

fn wait(mut look: impl FnMut() -> Option<Look>, early: bool, most: Most) -> Found {
    let started = Instant::now();
    let (mut last, mut full) = (Missing::default(), None);
    loop {
        let (since, limit, found) = match look() {
            None => return Found::Unreadable,
            Some(Look::Fits) if early => return Found::SetUp { last },
            Some(Look::Fits) => return Found::Room,
            Some(Look::Missing(missing)) => {
                last = missing;
                (started, most.set_up, Found::NeverSetUp { missing })
            }
            Some(Look::Full) => (*full.get_or_insert_with(Instant::now), most.full, Found::StillFull),
        };
        if since.elapsed() >= limit {
            return found;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    Stop,
    Request,
}

fn tell(found: Found, by: By, end: End, pool: u64, waited: Duration) {
    static TOLD: [AtomicU32; 9] = [const { AtomicU32::new(0) }; 9];
    let (case, missing, what) = match found {
        Found::NeverSetUp { missing } if by == By::Request => (
            7,
            Some(missing),
            "the title asked a frame pool that was never set up, and it still is not: the request goes on as it is, \
             and none waits for that pool any more",
        ),
        Found::SetUp { last } => (
            0,
            Some(last),
            "the title asked a frame pool before its set-up had written it: waited for the set-up, and the allocation \
             starts again",
        ),
        Found::Room => {
            (1, None, "a frame pool of the title was full: waited for room, and the allocation starts again")
        }
        Found::NeverSetUp { missing } => (
            2,
            Some(missing),
            "the title asked a frame pool that was never set up, and it still is not: its stop stands",
        ),
        Found::StillFull => (3, None, "a frame pool of the title was full, and it still is: its stop stands"),
        Found::Refused => (
            8,
            None,
            "the title stopped again and again in a frame pool where its request was found to fit: its stop stands",
        ),
        Found::LockNotHeld => (
            4,
            None,
            "the title stopped in a frame pool, but its lock is not held as expected: nothing was changed, its stop \
             stands",
        ),
        Found::OtherCode => {
            (5, None, "the title stopped in a frame pool, but the code there is not the expected one: its stop stands")
        }
        Found::Unreadable => {
            (6, None, "the title stopped in a frame pool whose request or figures cannot be read: its stop stands")
        }
    };
    if TOLD[case].fetch_add(1, Ordering::Relaxed) >= LINES {
        return;
    }
    let missing = missing.map(names);
    let waited_ms = waited.as_millis() as u64;
    tracing::warn!(pool, ?end, waited_ms, last_missing = missing.as_deref(), "{what}");
}

#[cfg(test)]
mod tests;
