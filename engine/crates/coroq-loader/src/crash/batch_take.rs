// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{EXCEPTION_BREAKPOINT, GetLastError, SetLastError};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

use super::unwind::diagnostic_bytes;

pub(crate) const SWITCH: &str = "COROQ_FRAME_BATCH_WAIT";

const POOL_POINTER: usize = 0x99a_ad38;
const TAKEN: usize = 0x10;
const FREE_HEAD: usize = 0x20;
const FREE_INDEX: u64 = 0x1_ffff;
const FREE_NONE: u64 = 0x1_fffe;

const RETEST_RVA: usize = 0x8f_6607;
const RETEST_CODE: [u8; 22] = [
    0x48, 0x8b, 0x0d, 0x2a, 0x47, 0x0b, 0x09, 0x48, 0x8b, 0x41, 0x20, 0x3d, 0xfe, 0xff, 0x01, 0x00, 0x0f, 0x84, 0xca,
    0x01, 0x00, 0x00,
];
const BREAK_RVA: usize = 0x8f_67e7;
const EMPTY_RSI: u64 = 0xffff_ffff_0000_0000;
const WAIT_MOST: Duration = Duration::from_secs(5);
const LONG_WAIT: Duration = Duration::from_millis(100);
const LINE_EVERY: Duration = Duration::from_secs(10);

static IMAGE: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn register(base: usize, hash: &blake3::Hash) {
    let value = std::env::var_os(SWITCH);
    let image = crate::report::assertions::selected(base, hash, value.as_deref());
    let image = if image != 0 && matches_image(image) { image } else { 0 };
    IMAGE.store(image, Ordering::Release);
    tracing::info!(on = image != 0, "frame batch take: an empty pool waits up to 5 s for a context ({SWITCH})");
}

pub(crate) fn forget(base: usize) {
    let _ = IMAGE.compare_exchange(base, 0, Ordering::AcqRel, Ordering::Acquire);
}

fn matches_image(base: usize) -> bool {
    base != 0
        && base.checked_add(RETEST_RVA).and_then(diagnostic_bytes) == Some(RETEST_CODE)
        && base.checked_add(BREAK_RVA).and_then(diagnostic_bytes) == Some([0xcc])
}

fn in_pool<const N: usize>(base: usize, at: usize) -> Option<[u8; N]> {
    let pool = usize::from_le_bytes(diagnostic_bytes(base.checked_add(POOL_POINTER)?)?);
    if pool == 0 {
        return None;
    }
    diagnostic_bytes(pool.checked_add(at)?)
}

fn free(base: usize) -> Option<bool> {
    in_pool(base, FREE_HEAD).map(|head| u64::from_le_bytes(head) & FREE_INDEX != FREE_NONE)
}

fn taken(base: usize) -> Option<u32> {
    in_pool(base, TAKEN).map(u32::from_le_bytes)
}

fn line_due(waited: Duration, now: Duration, last: &AtomicU64) -> bool {
    let (now, told) = (now.as_millis() as u64, last.load(Ordering::Relaxed));
    waited > LONG_WAIT
        && (told == 0 || now.saturating_sub(told) >= LINE_EVERY.as_millis() as u64)
        && last.compare_exchange(told, now, Ordering::Relaxed, Ordering::Relaxed).is_ok()
}

fn tell(base: usize, waited: Duration, came_back: bool) {
    static LAST_LINE: AtomicU64 = AtomicU64::new(0);
    if line_due(waited, Duration::from_millis(unsafe { GetTickCount64() }), &LAST_LINE) {
        tracing::warn!(
            waited_ms = waited.as_millis() as u64,
            still_out = taken(base),
            came_back,
            "frame batch take: every frame batch was out and the title waited for one to come back; a long wait is a freeze \
             (one line every {} s at most, {SWITCH})",
            LINE_EVERY.as_secs()
        );
    }
}

pub(super) fn resume(fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let base = IMAGE.load(Ordering::Acquire);
    base != 0 && resume_within(base, fault, ctx, WAIT_MOST, || std::thread::sleep(Duration::from_millis(1)))
}

fn resume_within(base: usize, fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT, most: Duration, mut pause: impl FnMut()) -> bool {
    let at_break = |pc: usize| matches!(pc.checked_sub(base), Some(rva) if rva == BREAK_RVA || rva == BREAK_RVA + 1);
    if fault.ExceptionCode != EXCEPTION_BREAKPOINT
        || fault.ExceptionFlags != 0
        || !at_break(fault.ExceptionAddress as usize)
        || !at_break(ctx.Rip as usize)
        || ctx.Rax as u32 != FREE_NONE as u32
        || ctx.Rsi != EMPTY_RSI
    {
        return false;
    }
    let last = unsafe { GetLastError() };
    let retry = matches_image(base) && {
        let start = Instant::now();
        let came_back = loop {
            match free(base) {
                Some(true) => break true,
                Some(false) if start.elapsed() < most => pause(),
                _ => break false,
            }
        };
        tell(base, start.elapsed(), came_back);
        came_back
    };
    unsafe { SetLastError(last) };
    if retry {
        ctx.Rip = (base + RETEST_RVA) as u64;
    }
    retry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reload_and_the_empty_branch_reach_the_guarded_addresses() {
        let displacement = |at| i32::from_le_bytes(RETEST_CODE[at..at + 4].try_into().unwrap()) as isize;
        assert_eq!((RETEST_RVA + 7).wrapping_add_signed(displacement(3)), POOL_POINTER);
        assert_eq!(RETEST_CODE[10] as usize, FREE_HEAD);
        assert_eq!(displacement(12) as u64, FREE_NONE);
        assert_eq!((RETEST_RVA + RETEST_CODE.len()).wrapping_add_signed(displacement(18)), BREAK_RVA);
    }

    #[test]
    fn a_long_wait_is_told_and_no_more_than_once_in_ten_seconds() {
        let last = AtomicU64::new(0);
        let at = |s: u64| Duration::from_secs(1_000 + s);
        assert!(!line_due(LONG_WAIT, at(0), &last));
        assert_eq!(last.load(Ordering::Relaxed), 0);
        let long = LONG_WAIT + Duration::from_millis(1);
        assert!(line_due(long, at(0), &last));
        assert!(!line_due(long, at(0), &last));
        assert!(!line_due(WAIT_MOST, at(9), &last));
        assert!(!line_due(LONG_WAIT, at(10), &last));
        assert!(line_due(long, at(10), &last));
        assert!(!line_due(long, at(19), &last));
        assert!(line_due(WAIT_MOST, at(25), &last));
    }

    #[test]
    fn only_the_empty_take_waits_and_goes_back_to_its_test() {
        let mut image = vec![0u8; POOL_POINTER + size_of::<usize>()];
        let base = image.as_mut_ptr() as usize;
        image[RETEST_RVA..RETEST_RVA + RETEST_CODE.len()].copy_from_slice(&RETEST_CODE);
        assert!(!matches_image(base));
        image[BREAK_RVA] = 0xcc;
        image[RETEST_RVA] ^= 1;
        assert!(!matches_image(base));
        image[RETEST_RVA] ^= 1;
        assert!(!matches_image(0));
        assert!(matches_image(base));

        let (mut ctx, mut fault): (CONTEXT, EXCEPTION_RECORD) = unsafe { std::mem::zeroed() };
        let pc = base + BREAK_RVA;
        ctx.Rip = pc as u64;
        ctx.Rax = FREE_NONE | 0x1234_5678_0000_0000;
        ctx.Rsi = EMPTY_RSI;
        fault.ExceptionCode = EXCEPTION_BREAKPOINT;
        fault.ExceptionAddress = pc as *mut _;
        let no_wait = || panic!("unexpected wait");
        assert!(!resume_within(base, &fault, &mut ctx, WAIT_MOST, no_wait));
        image[POOL_POINTER..].copy_from_slice(&1usize.to_le_bytes());
        unsafe { SetLastError(42) };
        assert!(!resume_within(base, &fault, &mut ctx, WAIT_MOST, no_wait));
        assert_eq!(unsafe { GetLastError() }, 42);
        assert_eq!(ctx.Rip, pc as u64);

        let mut pool = [0u64; FREE_HEAD / 8 + 1];
        pool[TAKEN / 8] = 0x1234_5678_0000_0018;
        assert_eq!((free(base), taken(base)), (None, None));
        image[POOL_POINTER..].copy_from_slice(&(pool.as_mut_ptr() as usize).to_le_bytes());
        assert_eq!((free(base), taken(base)), (Some(true), Some(0x18)));
        let head = &mut pool[FREE_HEAD / 8];
        *head = FREE_NONE | 0x1234_0000_0000;
        assert!(!resume_within(base, &fault, &mut ctx, Duration::ZERO, no_wait));
        assert_eq!(ctx.Rip, pc as u64);

        unsafe { SetLastError(0x1234_5678) };
        assert!(resume_within(base, &fault, &mut ctx, WAIT_MOST, || {
            assert_eq!(*head & FREE_INDEX, FREE_NONE);
            *head = 2;
            unsafe { SetLastError(0xdead_beef) };
        }));
        assert_eq!(unsafe { GetLastError() }, 0x1234_5678);
        assert_eq!(ctx.Rip, (base + RETEST_RVA) as u64);

        ctx.Rip = (pc + 1) as u64;
        fault.ExceptionFlags = 1;
        assert!(!resume_within(base, &fault, &mut ctx, WAIT_MOST, no_wait));
        fault.ExceptionFlags = 0;
        fault.ExceptionAddress = (pc - 1) as *mut _;
        assert!(!resume_within(base, &fault, &mut ctx, WAIT_MOST, no_wait));
        fault.ExceptionAddress = (pc + 1) as *mut _;
        ctx.Rsi = 0;
        assert!(!resume_within(base, &fault, &mut ctx, WAIT_MOST, no_wait));
        ctx.Rsi = EMPTY_RSI;
        ctx.Rax = FREE_NONE | 0x2_0000;
        assert!(!resume_within(base, &fault, &mut ctx, WAIT_MOST, no_wait));
        ctx.Rax = FREE_NONE;
        image[BREAK_RVA] = 0x90;
        assert!(!resume_within(base, &fault, &mut ctx, WAIT_MOST, no_wait));
        image[BREAK_RVA] = 0xcc;
        assert!(resume_within(base, &fault, &mut ctx, WAIT_MOST, no_wait));
        assert_eq!(ctx.Rip, (base + RETEST_RVA) as u64);
        assert!(!resume_within(base, &fault, &mut ctx, WAIT_MOST, no_wait));
    }
}
