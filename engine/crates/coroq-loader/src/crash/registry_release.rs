// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{EXCEPTION_BREAKPOINT, GetLastError, SetLastError};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};

use super::unwind::diagnostic_bytes;

pub(crate) const SWITCH: &str = "COROQ_REGISTRY_RELEASE";

const RELEASE_RVA: usize = 0x81_0bb0;
const RELEASE_CODE: [u8; 21] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x89, 0xce, 0xe8, 0x22, 0x5a, 0x75, 0x04, 0x84, 0xc0, 0x75, 0x01, 0xcc,
    0x89, 0xf1,
];
const BREAK_AT: usize = 18;
const LEAVE_RVA: usize = 0x81_1067;
const LEAVE_CODE: [u8; 8] = [0x48, 0x83, 0xc4, 0x30, 0x5b, 0x5f, 0x5e, 0xc3];
const FRAME_BYTES: usize = 0x50;
#[cfg(test)]
const RETURN_AT: usize = 0x48;
const UNLOAD_CALLS: [(usize, [u8; 5]); 3] = [
    (0x1eb_8304, [0xe8, 0xa7, 0x88, 0x95, 0xfe]),
    (0x1eb_87ee, [0xe8, 0xbd, 0x83, 0x95, 0xfe]),
    (0x1eb_8841, [0xe8, 0x6a, 0x83, 0x95, 0xfe]),
];

static IMAGE: AtomicUsize = AtomicUsize::new(0);
static KEPT: AtomicU64 = AtomicU64::new(0);
static LAST_KEPT: AtomicU32 = AtomicU32::new(0);

pub(crate) fn register(base: usize, hash: &blake3::Hash) {
    let value = std::env::var_os(SWITCH);
    let image = crate::report::assertions::selected(base, hash, value.as_deref());
    let image = if image != 0 && matches_image(image) { image } else { 0 };
    IMAGE.store(image, Ordering::Release);
    tracing::info!(
        on = image != 0,
        "registry release: a streamed object still in use when its content is unloaded stays, instead of ending the \
         game ({SWITCH})"
    );
}

pub(crate) fn forget(base: usize) {
    let _ = IMAGE.compare_exchange(base, 0, Ordering::AcqRel, Ordering::Acquire);
}

pub(crate) fn report_line(out: &mut String) {
    line_of(KEPT.load(Ordering::Relaxed), LAST_KEPT.load(Ordering::Relaxed), out);
}

fn line_of(kept: u64, last: u32, out: &mut String) {
    if kept != 0 {
        let _ = writeln!(
            out,
            "registry release: streamed objects kept after their content was unloaded: {kept}, the last {last:#x}"
        );
    }
}

fn holds<const N: usize>(base: usize, rva: usize, code: &[u8; N]) -> bool {
    base.checked_add(rva).and_then(diagnostic_bytes).is_some_and(|found: [u8; N]| found == *code)
}

fn matches_image(base: usize) -> bool {
    base != 0
        && holds(base, RELEASE_RVA, &RELEASE_CODE)
        && holds(base, LEAVE_RVA, &LEAVE_CODE)
        && UNLOAD_CALLS.iter().all(|(rva, code)| holds(base, *rva, code))
}

fn called_by_unload(base: usize, frame: &[u8; FRAME_BYTES]) -> bool {
    let Some(slot) = frame.last_chunk::<8>() else { return false };
    let back = usize::from_le_bytes(*slot);
    UNLOAD_CALLS.iter().any(|(rva, code)| base.checked_add(rva + code.len()) == Some(back))
}

pub(super) fn resume(fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let base = IMAGE.load(Ordering::Acquire);
    if base == 0 || !resume_within(base, fault, ctx) {
        return false;
    }
    let object = ctx.Rsi as u32;
    LAST_KEPT.store(object, Ordering::Relaxed);
    let kept = KEPT.fetch_add(1, Ordering::Relaxed) + 1;
    if kept.is_power_of_two() {
        let last = unsafe { GetLastError() };
        tracing::warn!(
            kept,
            object = format_args!("{object:#x}"),
            "registry release: the title unloads content while a streamed object of it is still in use or loading: the \
             object stays and the game goes on ({SWITCH}=0: the title's stop stands)"
        );
        unsafe { SetLastError(last) };
    }
    true
}

fn resume_within(base: usize, fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let stop = RELEASE_RVA + BREAK_AT;
    let at_break = |pc: usize| matches!(pc.checked_sub(base), Some(rva) if rva == stop || rva == stop + 1);
    if fault.ExceptionCode != EXCEPTION_BREAKPOINT
        || fault.ExceptionFlags != 0
        || !at_break(fault.ExceptionAddress as usize)
        || !at_break(ctx.Rip as usize)
        || ctx.Rax as u8 != 0
        || ctx.Rsi > u64::from(u32::MAX)
        || ctx.Rsp % 16 != 0
    {
        return false;
    }
    let last = unsafe { GetLastError() };
    let leaves = matches_image(base)
        && diagnostic_bytes(ctx.Rsp as usize).is_some_and(|frame| called_by_unload(base, &frame));
    unsafe { SetLastError(last) };
    if leaves {
        ctx.Rip = (base + LEAVE_RVA) as u64;
    }
    leaves
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
        RemoveVectoredExceptionHandler,
    };
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, VirtualAlloc, VirtualFree,
    };

    use super::*;

    #[repr(align(16))]
    struct Frame([u64; FRAME_BYTES / 8]);

    fn image() -> Vec<u8> {
        let (last, code) = UNLOAD_CALLS[2];
        let mut image = vec![0u8; last + code.len()];
        image[RELEASE_RVA..][..RELEASE_CODE.len()].copy_from_slice(&RELEASE_CODE);
        image[LEAVE_RVA..][..LEAVE_CODE.len()].copy_from_slice(&LEAVE_CODE);
        for (rva, code) in UNLOAD_CALLS {
            image[rva..][..code.len()].copy_from_slice(&code);
        }
        image
    }

    fn refused(base: usize, frame: &Frame) -> (CONTEXT, EXCEPTION_RECORD) {
        let (mut ctx, mut fault): (CONTEXT, EXCEPTION_RECORD) = unsafe { std::mem::zeroed() };
        let pc = base + RELEASE_RVA + BREAK_AT;
        ctx.Rip = pc as u64;
        ctx.Rax = 0x1234_5600;
        ctx.Rsi = 0x0123_4567;
        ctx.Rsp = frame.0.as_ptr() as u64;
        fault.ExceptionCode = EXCEPTION_BREAKPOINT;
        fault.ExceptionAddress = pc as *mut _;
        (ctx, fault)
    }

    fn frame_of(base: usize, call: usize) -> Frame {
        let mut frame = Frame([0; FRAME_BYTES / 8]);
        frame.0[RETURN_AT / 8] = (base + call + 5) as u64;
        frame
    }

    #[test]
    fn the_break_the_way_out_and_the_calls_belong_together() {
        assert_eq!(RELEASE_CODE[BREAK_AT], 0xcc);
        assert_eq!(RELEASE_CODE[BREAK_AT - 2..BREAK_AT], [0x75, 0x01]);
        let (pushed, room) = (&RELEASE_CODE[..3], RELEASE_CODE[6]);
        let popped: Vec<u8> = LEAVE_CODE[4..7].iter().rev().map(|pop| pop - 8).collect();
        assert_eq!((pushed, room), (popped.as_slice(), LEAVE_CODE[3]));
        assert_eq!(usize::from(room) + 8 * pushed.len(), RETURN_AT);
        assert_eq!(RETURN_AT + 8, FRAME_BYTES);
        assert_eq!(LEAVE_CODE[7], 0xc3);
        for (rva, code) in UNLOAD_CALLS {
            let distance = i32::from_le_bytes(code[1..].try_into().unwrap()) as isize;
            assert_eq!((rva + code.len()).wrapping_add_signed(distance), RELEASE_RVA);
        }
    }

    #[test]
    fn a_refused_release_of_an_unload_goes_back_to_its_caller() {
        let image = image();
        let base = image.as_ptr() as usize;
        for (call, _) in UNLOAD_CALLS {
            let frame = frame_of(base, call);
            let (mut ctx, mut fault) = refused(base, &frame);
            let (rsp, rsi) = (ctx.Rsp, ctx.Rsi);
            unsafe { SetLastError(0x1234_5678) };
            assert!(resume_within(base, &fault, &mut ctx));
            assert_eq!(unsafe { GetLastError() }, 0x1234_5678);
            assert_eq!((ctx.Rip, ctx.Rsp, ctx.Rsi), ((base + LEAVE_RVA) as u64, rsp, rsi));
            assert!(!resume_within(base, &fault, &mut ctx));
            let past = base + RELEASE_RVA + BREAK_AT + 1;
            ctx.Rip = past as u64;
            fault.ExceptionAddress = past as *mut _;
            assert!(resume_within(base, &fault, &mut ctx));
        }
    }

    #[test]
    fn another_code_address_or_frame_keeps_the_title_s_stop() {
        let mut image = image();
        let base = image.as_ptr() as usize;
        let frame = frame_of(base, UNLOAD_CALLS[1].0);
        let stands = |frame: &Frame, change: &dyn Fn(&mut CONTEXT, &mut EXCEPTION_RECORD)| {
            let (mut ctx, mut fault) = refused(base, frame);
            change(&mut ctx, &mut fault);
            let rip = ctx.Rip;
            unsafe { SetLastError(42) };
            let stands = !resume_within(base, &fault, &mut ctx);
            stands && ctx.Rip == rip && unsafe { GetLastError() } == 42
        };
        assert!(!stands(&frame, &|_, _| {}));
        assert!(stands(&frame, &|_, fault| fault.ExceptionCode = EXCEPTION_BREAKPOINT + 1));
        assert!(stands(&frame, &|_, fault| fault.ExceptionFlags = 1));
        assert!(stands(&frame, &|_, fault| fault.ExceptionAddress = (base + RELEASE_RVA) as *mut _));
        assert!(stands(&frame, &|ctx, _| ctx.Rip = (base + LEAVE_RVA) as u64));
        assert!(stands(&frame, &|ctx, _| ctx.Rax = 1));
        assert!(stands(&frame, &|ctx, _| ctx.Rsi = 1 << 32));
        assert!(stands(&frame, &|ctx, _| ctx.Rsp += 8));
        assert!(stands(&frame, &|ctx, _| ctx.Rsp = 0));
        for call in [0x3d_61bb, 0x21b_d6dd, 0x21b_daa5, 0x23d_a8e1, UNLOAD_CALLS[1].0 + 1] {
            assert!(stands(&frame_of(base, call), &|_, _| {}), "{call:#x}");
        }
        assert!(!matches_image(0));
        assert!(matches_image(base));
        let places = [RELEASE_RVA, RELEASE_RVA + BREAK_AT, LEAVE_RVA + 7, UNLOAD_CALLS[0].0 + 1, UNLOAD_CALLS[2].0];
        for at in places {
            image[at] ^= 1;
            let (mut ctx, fault) = refused(base, &frame);
            assert!(!matches_image(base) && !resume_within(base, &fault, &mut ctx), "{at:#x}");
            image[at] ^= 1;
        }
        assert!(matches_image(base));
    }

    #[test]
    fn a_later_crash_report_tells_what_stayed() {
        let mut out = String::new();
        line_of(0, 0, &mut out);
        assert!(out.is_empty());
        line_of(3, 0x0123_4567, &mut out);
        assert_eq!(
            out,
            "registry release: streamed objects kept after their content was unloaded: 3, the last 0x1234567\n"
        );
    }

    unsafe extern "system" fn first_handler(info: *mut EXCEPTION_POINTERS) -> i32 {
        let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
        if resume(record, context) { EXCEPTION_CONTINUE_EXECUTION } else { EXCEPTION_CONTINUE_SEARCH }
    }

    unsafe fn put(at: usize, bytes: &[u8]) {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) };
    }

    #[test]
    fn a_real_stop_of_the_title_s_code_goes_on_in_its_caller() {
        const REMOVE_RVA: usize = 0x4f6_65e0;
        const HELD: [u64; 3] = [0x1111_2222_3333_4444, 0x5555_6666_7777_8888, 0x9999_aaaa_bbbb_cccc];
        let mut before = vec![0x53, 0x56, 0x57, 0x41, 0x54, 0x48, 0x83, 0xec, 0x28, 0x49, 0x89, 0xcc];
        for (register, value) in [0xbb, 0xbe, 0xbf].into_iter().zip(HELD) {
            before.extend_from_slice(&[0x48, register]);
            before.extend_from_slice(&value.to_le_bytes());
        }
        before.extend_from_slice(&[0xb9, 0x67, 0x45, 0x23, 0x01]);
        let after = [
            0x49, 0x89, 0x1c, 0x24, 0x49, 0x89, 0x74, 0x24, 0x08, 0x49, 0x89, 0x7c, 0x24, 0x10, 0x49, 0x89, 0x64, 0x24,
            0x18, 0x48, 0x83, 0xc4, 0x28, 0x41, 0x5c, 0x5f, 0x5e, 0x5b, 0xc3,
        ];
        unsafe {
            let base = VirtualAlloc(std::ptr::null(), REMOVE_RVA + 0x1000, MEM_RESERVE, PAGE_NOACCESS) as usize;
            assert_ne!(base, 0);
            for page in [RELEASE_RVA, LEAVE_RVA, UNLOAD_CALLS[0].0, REMOVE_RVA].map(|rva| base + rva & !0xfff) {
                assert!(!VirtualAlloc(page as *const _, 0x1000, MEM_COMMIT, PAGE_EXECUTE_READWRITE).is_null());
            }
            put(base + RELEASE_RVA, &RELEASE_CODE);
            put(base + RELEASE_RVA + RELEASE_CODE.len(), &[0x0f, 0x0b]);
            put(base + LEAVE_RVA, &LEAVE_CODE);
            put(base + REMOVE_RVA, &[0x31, 0xc0, 0xc3]);
            for (rva, code) in UNLOAD_CALLS {
                put(base + rva - before.len(), &before);
                put(base + rva, &code);
                put(base + rva + code.len(), &after);
            }
            assert!(matches_image(base));
            IMAGE.store(base, Ordering::Release);
            let handler = AddVectoredExceptionHandler(1, Some(first_handler));
            for (n, (rva, _)) in (1u64..).zip(UNLOAD_CALLS) {
                let unload: extern "system" fn(*mut u64) = std::mem::transmute(base + rva - before.len());
                let mut held = [0u64; 4];
                SetLastError(0x4321);
                unload(held.as_mut_ptr());
                assert_eq!(GetLastError(), 0x4321);
                assert_eq!((&held[..3], held[3] % 16), (&HELD[..], 0));
                assert_eq!((KEPT.load(Ordering::Relaxed), LAST_KEPT.load(Ordering::Relaxed)), (n, 0x0123_4567));
            }
            RemoveVectoredExceptionHandler(handler);
            forget(base);
            assert_eq!(IMAGE.load(Ordering::Relaxed), 0);
            VirtualFree(base as *mut _, 0, MEM_RELEASE);
        }
    }
}
