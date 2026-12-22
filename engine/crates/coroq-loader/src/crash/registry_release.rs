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

const STORE_RVA: usize = 0x1bb_67b0;
const STORE_CODE: [u8; 9] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x48];
const STORE_SLOTS_RVA: usize = 0x1bb_6834;
const STORE_SLOTS_CODE: [u8; 15] =
    [0x48, 0x8d, 0x7c, 0x24, 0x28, 0x48, 0x8d, 0x5c, 0x24, 0x2c, 0x4c, 0x8d, 0x74, 0x24, 0x30];
const STORE_LOOP_RVA: usize = 0x1bb_685e;
const STORE_LOOP_CODE: [u8; 22] = [
    0x8b, 0x4c, 0x24, 0x2c, 0xe8, 0x79, 0xfd, 0x3a, 0x03, 0x84, 0xc0, 0x75, 0x01, 0xcc, 0x4c, 0x89, 0xf1, 0xe8, 0xec,
    0x3e, 0x2f, 0x03,
];
const STORE_BREAK_AT: usize = 13;
const STORE_CALL: (usize, [u8; 5]) = (0x58a_66d2, [0xe8, 0xd9, 0x00, 0x31, 0xfc]);
const STORE_FRAME_BYTES: usize = 0x70;
const STORE_OBJECT_AT: usize = 0x2c;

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

pub fn refused_releases() -> Option<u64> {
    (IMAGE.load(Ordering::Acquire) != 0).then(|| KEPT.load(Ordering::Relaxed))
}

pub(crate) fn report_line(out: &mut String) {
    line_of(KEPT.load(Ordering::Relaxed), LAST_KEPT.load(Ordering::Relaxed), out);
}

fn line_of(kept: u64, last: u32, out: &mut String) {
    if kept != 0 {
        let _ = writeln!(
            out,
            "registry release: times a streamed object stayed, still in use when the title removed it: {kept}, the last \
             {last:#x}"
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
        && UNLOAD_CALLS.iter().chain([&STORE_CALL]).all(|(rva, code)| holds(base, *rva, code))
        && holds(base, STORE_RVA, &STORE_CODE)
        && holds(base, STORE_SLOTS_RVA, &STORE_SLOTS_CODE)
        && holds(base, STORE_LOOP_RVA, &STORE_LOOP_CODE)
}

fn called_from(base: usize, frame: &[u8], calls: &[(usize, [u8; 5])]) -> bool {
    let Some(slot) = frame.last_chunk::<8>() else { return false };
    let back = usize::from_le_bytes(*slot);
    calls.iter().any(|(rva, code)| base.checked_add(rva + code.len()) == Some(back))
}

#[derive(Debug, PartialEq, Eq)]
struct Kept {
    object: u32,
    resume: usize,
    title: &'static str,
}

fn kept_by_an_unload(base: usize, ctx: &CONTEXT) -> Option<Kept> {
    let object = u32::try_from(ctx.Rsi).ok()?;
    let frame = diagnostic_bytes::<FRAME_BYTES>(ctx.Rsp as usize)?;
    called_from(base, &frame, &UNLOAD_CALLS).then_some(Kept { object, resume: LEAVE_RVA, title: "unloads content" })
}

fn kept_by_the_navigation_store(base: usize, ctx: &CONTEXT) -> Option<Kept> {
    if [ctx.Rdi, ctx.Rbx, ctx.R14] != [0x28, STORE_OBJECT_AT as u64, 0x30].map(|slot| ctx.Rsp.wrapping_add(slot)) {
        return None;
    }
    let frame = diagnostic_bytes::<STORE_FRAME_BYTES>(ctx.Rsp as usize)?;
    let object = u32::from_le_bytes(*frame[STORE_OBJECT_AT..].first_chunk()?);
    called_from(base, &frame, &[STORE_CALL]).then_some(Kept {
        object,
        resume: STORE_LOOP_RVA + STORE_BREAK_AT + 1,
        title: "empties its navigation data",
    })
}

pub(super) fn resume(fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let base = IMAGE.load(Ordering::Acquire);
    if base == 0 {
        return false;
    }
    let Some(Kept { object, title, .. }) = resume_within(base, fault, ctx) else { return false };
    LAST_KEPT.store(object, Ordering::Relaxed);
    let kept = KEPT.fetch_add(1, Ordering::Relaxed) + 1;
    if kept.is_power_of_two() {
        let last = unsafe { GetLastError() };
        tracing::warn!(
            times = kept,
            object = format_args!("{object:#x}"),
            "registry release: the title {title} while a streamed object of it is still in use or loading: the object \
             stays and the game goes on ({SWITCH}=0: the title's stop stands)"
        );
        unsafe { SetLastError(last) };
    }
    true
}

fn resume_within(base: usize, fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> Option<Kept> {
    let stops = [
        (RELEASE_RVA + BREAK_AT, kept_by_an_unload as fn(usize, &CONTEXT) -> Option<Kept>),
        (STORE_LOOP_RVA + STORE_BREAK_AT, kept_by_the_navigation_store),
    ];
    let places = [fault.ExceptionAddress as usize, ctx.Rip as usize].map(|pc| pc.wrapping_sub(base));
    let (_, kept) = stops.into_iter().find(|(stop, _)| places.iter().all(|rva| (*stop..=stop + 1).contains(rva)))?;
    if fault.ExceptionCode != EXCEPTION_BREAKPOINT
        || fault.ExceptionFlags != 0
        || ctx.Rax as u8 != 0
        || ctx.Rsp % 16 != 0
    {
        return None;
    }
    let last = unsafe { GetLastError() };
    let kept = matches_image(base).then(|| kept(base, ctx)).flatten();
    unsafe { SetLastError(last) };
    let kept = kept?;
    ctx.Rip = (base + kept.resume) as u64;
    Some(kept)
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

    const STORE_RETURN_AT: usize = 0x68;
    const STORE_NEXT: usize = STORE_LOOP_RVA + STORE_BREAK_AT + 1;

    #[repr(align(16))]
    struct Frame([u64; FRAME_BYTES / 8]);

    #[repr(align(16))]
    struct StoreFrame([u64; STORE_FRAME_BYTES / 8]);

    fn image() -> Vec<u8> {
        let (last, code) = STORE_CALL;
        let mut image = vec![0u8; last + code.len()];
        image[RELEASE_RVA..][..RELEASE_CODE.len()].copy_from_slice(&RELEASE_CODE);
        image[LEAVE_RVA..][..LEAVE_CODE.len()].copy_from_slice(&LEAVE_CODE);
        image[STORE_RVA..][..STORE_CODE.len()].copy_from_slice(&STORE_CODE);
        image[STORE_SLOTS_RVA..][..STORE_SLOTS_CODE.len()].copy_from_slice(&STORE_SLOTS_CODE);
        image[STORE_LOOP_RVA..][..STORE_LOOP_CODE.len()].copy_from_slice(&STORE_LOOP_CODE);
        for (rva, code) in UNLOAD_CALLS.into_iter().chain([STORE_CALL]) {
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

    fn refused_in_the_store(base: usize, frame: &StoreFrame) -> (CONTEXT, EXCEPTION_RECORD) {
        let (mut ctx, mut fault): (CONTEXT, EXCEPTION_RECORD) = unsafe { std::mem::zeroed() };
        let pc = base + STORE_LOOP_RVA + STORE_BREAK_AT;
        ctx.Rip = pc as u64;
        ctx.Rax = 0x1234_5600;
        ctx.Rsp = frame.0.as_ptr() as u64;
        (ctx.Rdi, ctx.Rbx, ctx.R14) = (ctx.Rsp + 0x28, ctx.Rsp + 0x2c, ctx.Rsp + 0x30);
        fault.ExceptionCode = EXCEPTION_BREAKPOINT;
        fault.ExceptionAddress = pc as *mut _;
        (ctx, fault)
    }

    fn store_frame_of(base: usize, call: usize) -> StoreFrame {
        let mut frame = StoreFrame([0; STORE_FRAME_BYTES / 8]);
        frame.0[STORE_OBJECT_AT / 8] = 0x0765_4321 << 32;
        frame.0[STORE_RETURN_AT / 8] = (base + call + 5) as u64;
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
            assert_eq!(aim(rva, &code), RELEASE_RVA);
        }
    }

    fn aim(rva: usize, call: &[u8]) -> usize {
        assert_eq!(call[0], 0xe8);
        let distance = i32::from_le_bytes(call[1..5].try_into().unwrap()) as isize;
        (rva + 5).wrapping_add_signed(distance)
    }

    #[test]
    fn the_loop_of_the_navigation_store_goes_on_to_its_next_object() {
        assert_eq!(STORE_LOOP_CODE[STORE_BREAK_AT - 4..=STORE_BREAK_AT], [0x84, 0xc0, 0x75, 0x01, 0xcc]);
        assert_eq!(STORE_LOOP_CODE[STORE_BREAK_AT + 1..][..3], [0x4c, 0x89, 0xf1]);
        assert_eq!(STORE_LOOP_CODE[..4], [0x8b, 0x4c, 0x24, STORE_OBJECT_AT as u8]);
        assert_eq!(aim(STORE_LOOP_RVA + 4, &STORE_LOOP_CODE[4..]), aim(RELEASE_RVA + 9, &RELEASE_CODE[9..]));
        assert_eq!(aim(STORE_CALL.0, &STORE_CALL.1), STORE_RVA);
        let pushed = [&STORE_CODE[..2], &STORE_CODE[2..3], &STORE_CODE[3..4], &STORE_CODE[4..5]];
        assert_eq!(pushed, [&[0x41, 0x56][..], &[0x56], &[0x57], &[0x53]]);
        assert_eq!(usize::from(STORE_CODE[8]) + 8 * pushed.len(), STORE_RETURN_AT);
        assert_eq!(STORE_RETURN_AT + 8, STORE_FRAME_BYTES);
        assert_eq!([4, 9, 14].map(|at| STORE_SLOTS_CODE[at]), [0x28, 0x2c, 0x30]);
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
            let kept = resume_within(base, &fault, &mut ctx).unwrap();
            assert_eq!((kept.object, kept.resume, kept.title), (0x0123_4567, LEAVE_RVA, "unloads content"));
            assert_eq!(unsafe { GetLastError() }, 0x1234_5678);
            assert_eq!((ctx.Rip, ctx.Rsp, ctx.Rsi), ((base + LEAVE_RVA) as u64, rsp, rsi));
            assert!(resume_within(base, &fault, &mut ctx).is_none());
            let past = base + RELEASE_RVA + BREAK_AT + 1;
            ctx.Rip = past as u64;
            fault.ExceptionAddress = past as *mut _;
            assert!(resume_within(base, &fault, &mut ctx).is_some());
        }
    }

    #[test]
    fn a_refused_release_of_the_navigation_store_goes_on_to_the_next_object() {
        let image = image();
        let base = image.as_ptr() as usize;
        let frame = store_frame_of(base, STORE_CALL.0);
        for past in [0, 1] {
            let (mut ctx, mut fault) = refused_in_the_store(base, &frame);
            ctx.Rip += past;
            fault.ExceptionAddress = ctx.Rip as *mut _;
            let held = (ctx.Rsp, ctx.Rdi, ctx.Rbx, ctx.R14);
            unsafe { SetLastError(0x1234_5678) };
            let kept = resume_within(base, &fault, &mut ctx).unwrap();
            assert_eq!((kept.object, kept.resume), (0x0765_4321, STORE_NEXT));
            assert_eq!(kept.title, "empties its navigation data");
            assert_eq!(unsafe { GetLastError() }, 0x1234_5678);
            assert_eq!(ctx.Rip, (base + STORE_NEXT) as u64);
            assert_eq!((ctx.Rsp, ctx.Rdi, ctx.Rbx, ctx.R14), held);
        }
    }

    #[test]
    fn another_loop_or_frame_of_the_navigation_store_keeps_the_title_s_stop() {
        let mut image = image();
        let base = image.as_ptr() as usize;
        let frame = store_frame_of(base, STORE_CALL.0);
        let stands = |frame: &StoreFrame, change: &dyn Fn(&mut CONTEXT, &mut EXCEPTION_RECORD)| {
            let (mut ctx, mut fault) = refused_in_the_store(base, frame);
            change(&mut ctx, &mut fault);
            let rip = ctx.Rip;
            resume_within(base, &fault, &mut ctx).is_none() && ctx.Rip == rip
        };
        assert!(!stands(&frame, &|_, _| {}));
        assert!(stands(&frame, &|_, fault| fault.ExceptionCode = EXCEPTION_BREAKPOINT + 1));
        assert!(stands(&frame, &|_, fault| fault.ExceptionFlags = 1));
        assert!(stands(&frame, &|_, fault| fault.ExceptionAddress = (base + RELEASE_RVA + BREAK_AT) as *mut _));
        assert!(stands(&frame, &|ctx, _| ctx.Rip = (base + RELEASE_RVA + BREAK_AT) as u64));
        assert!(stands(&frame, &|ctx, _| ctx.Rax = 1));
        assert!(stands(&frame, &|ctx, _| ctx.Rdi += 4));
        assert!(stands(&frame, &|ctx, _| ctx.Rbx += 4));
        assert!(stands(&frame, &|ctx, _| ctx.R14 += 8));
        assert!(stands(&frame, &|ctx, _| {
            ctx.Rsp += 8;
            (ctx.Rdi, ctx.Rbx, ctx.R14) = (ctx.Rsp + 0x28, ctx.Rsp + 0x2c, ctx.Rsp + 0x30);
        }));
        for call in [UNLOAD_CALLS[0].0, 0x58a_66c6, STORE_CALL.0 + 1] {
            assert!(stands(&store_frame_of(base, call), &|_, _| {}), "{call:#x}");
        }
        for at in [STORE_RVA + 8, STORE_SLOTS_RVA + 14, STORE_LOOP_RVA, STORE_NEXT, STORE_CALL.0 + 4] {
            image[at] ^= 1;
            let (mut ctx, fault) = refused_in_the_store(base, &frame);
            assert!(!matches_image(base) && resume_within(base, &fault, &mut ctx).is_none(), "{at:#x}");
            image[at] ^= 1;
        }
        assert!(matches_image(base));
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
            let stands = resume_within(base, &fault, &mut ctx).is_none();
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
            assert!(!matches_image(base) && resume_within(base, &fault, &mut ctx).is_none(), "{at:#x}");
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
            "registry release: times a streamed object stayed, still in use when the title removed it: 3, the last \
             0x1234567\n"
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
        const NEXT_RVA: usize = 0x4ea_a760;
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
        let jump = |from: usize, to: usize| [0xeb, u8::try_from(to - from - 2).unwrap()];
        unsafe {
            let base = VirtualAlloc(std::ptr::null(), STORE_CALL.0 + 0x1000, MEM_RESERVE, PAGE_NOACCESS) as usize;
            assert_ne!(base, 0);
            let ran = [RELEASE_RVA, LEAVE_RVA, UNLOAD_CALLS[0].0, REMOVE_RVA, STORE_RVA, STORE_CALL.0, NEXT_RVA];
            for page in ran.map(|rva| (base + rva) & !0xfff) {
                assert!(!VirtualAlloc(page as *const _, 0x1000, MEM_COMMIT, PAGE_EXECUTE_READWRITE).is_null());
            }
            put(base + RELEASE_RVA, &RELEASE_CODE);
            put(base + RELEASE_RVA + RELEASE_CODE.len(), &[0x0f, 0x0b]);
            put(base + LEAVE_RVA, &LEAVE_CODE);
            put(base + REMOVE_RVA, &[0x31, 0xc0, 0xc3]);
            for (rva, code) in UNLOAD_CALLS.into_iter().chain([STORE_CALL]) {
                put(base + rva - before.len(), &before);
                put(base + rva, &code);
                put(base + rva + code.len(), &after);
            }
            let (first, slots_end) = (STORE_RVA + STORE_CODE.len(), STORE_SLOTS_RVA + STORE_SLOTS_CODE.len());
            put(base + STORE_RVA, &STORE_CODE);
            put(base + first, &[0x89, 0x4c, 0x24, 0x2c, 0x4c, 0x89, 0x64, 0x24, 0x30]);
            put(base + first + 9, &jump(first + 9, STORE_SLOTS_RVA));
            put(base + STORE_SLOTS_RVA, &STORE_SLOTS_CODE);
            put(base + slots_end, &jump(slots_end, STORE_LOOP_RVA));
            put(base + STORE_LOOP_RVA, &STORE_LOOP_CODE);
            put(
                base + STORE_LOOP_RVA + STORE_LOOP_CODE.len(),
                &[0x48, 0x83, 0xc4, 0x48, 0x5b, 0x5f, 0x5e, 0x41, 0x5e, 0xc3],
            );
            put(base + NEXT_RVA, &[0x48, 0x8b, 0x01, 0x48, 0xff, 0x40, 0x20, 0xc3]);
            assert!(matches_image(base));
            IMAGE.store(base, Ordering::Release);
            let handler = AddVectoredExceptionHandler(1, Some(first_handler));
            for (n, (rva, _)) in (1u64..).zip(UNLOAD_CALLS.into_iter().chain([STORE_CALL])) {
                let unload: extern "system" fn(*mut u64) = std::mem::transmute(base + rva - before.len());
                let mut held = [0u64; 5];
                SetLastError(0x4321);
                unload(held.as_mut_ptr());
                assert_eq!(GetLastError(), 0x4321);
                assert_eq!((&held[..3], held[3] % 16), (&HELD[..], 0));
                assert_eq!(held[4], u64::from(rva == STORE_CALL.0));
                assert_eq!((KEPT.load(Ordering::Relaxed), LAST_KEPT.load(Ordering::Relaxed)), (n, 0x0123_4567));
            }
            RemoveVectoredExceptionHandler(handler);
            forget(base);
            assert_eq!(IMAGE.load(Ordering::Relaxed), 0);
            VirtualFree(base as *mut _, 0, MEM_RELEASE);
        }
    }
}
