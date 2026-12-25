// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(target_arch = "x86_64")]
std::arch::global_asm!(
    ".section .text,\"xr\"",
    ".p2align 4",
    ".globl coroq_read_in_place",
    ".def coroq_read_in_place; .scl 2; .type 32; .endef",
    ".seh_proc coroq_read_in_place",
    "coroq_read_in_place:",
    ".seh_endprologue",
    ".globl coroq_read_in_place_at",
    "coroq_read_in_place_at:",
    "cmp r8, 64",
    "jb 8f",
    "2:",
    "movdqu xmm0, [rdx]",
    "movdqu xmm1, [rdx + 16]",
    "movdqu xmm2, [rdx + 32]",
    "movdqu xmm3, [rdx + 48]",
    "movdqu [rcx], xmm0",
    "movdqu [rcx + 16], xmm1",
    "movdqu [rcx + 32], xmm2",
    "movdqu [rcx + 48], xmm3",
    "add rdx, 64",
    "add rcx, 64",
    "sub r8, 64",
    "jz 7f",
    "cmp r8, 64",
    "jae 2b",
    "8:",
    "cmp r8, 32",
    "jb 3f",
    "lea r9, [rdx + r8 - 32]",
    "lea r10, [rcx + r8 - 32]",
    "movdqu xmm0, [rdx]",
    "movdqu xmm1, [rdx + 16]",
    "movdqu [rcx], xmm0",
    "movdqu [rcx + 16], xmm1",
    "movdqu xmm0, [r9]",
    "movdqu xmm1, [r9 + 16]",
    "movdqu [r10], xmm0",
    "movdqu [r10 + 16], xmm1",
    "jmp 7f",
    "3:",
    "cmp r8, 16",
    "jb 4f",
    "movdqu xmm0, [rdx]",
    "movdqu xmm1, [rdx + r8 - 16]",
    "movdqu [rcx], xmm0",
    "movdqu [rcx + r8 - 16], xmm1",
    "jmp 7f",
    "4:",
    "cmp r8, 8",
    "jb 5f",
    "mov rax, [rdx]",
    "mov r9, [rdx + r8 - 8]",
    "mov [rcx], rax",
    "mov [rcx + r8 - 8], r9",
    "jmp 7f",
    "5:",
    "cmp r8, 4",
    "jb 6f",
    "mov eax, [rdx]",
    "mov r9d, [rdx + r8 - 4]",
    "mov [rcx], eax",
    "mov [rcx + r8 - 4], r9d",
    "jmp 7f",
    "6:",
    "test r8, r8",
    "jz 7f",
    "mov r9, r8",
    "shr r9, 1",
    "mov al, [rdx]",
    "mov r10b, [rdx + r9]",
    "mov r11b, [rdx + r8 - 1]",
    "mov [rcx], al",
    "mov [rcx + r9], r10b",
    "mov [rcx + r8 - 1], r11b",
    "7:",
    ".globl coroq_read_in_place_end",
    "coroq_read_in_place_end:",
    "xor eax, eax",
    "ret",
    ".globl coroq_read_in_place_fault",
    "coroq_read_in_place_fault:",
    "mov eax, 1",
    "ret",
    ".seh_endproc",
    ".p2align 4",
    ".globl coroq_read_in_place_avx2",
    ".def coroq_read_in_place_avx2; .scl 2; .type 32; .endef",
    ".seh_proc coroq_read_in_place_avx2",
    "coroq_read_in_place_avx2:",
    ".seh_endprologue",
    ".globl coroq_read_in_place_avx2_at",
    "coroq_read_in_place_avx2_at:",
    "cmp r8, 256",
    "jb 3f",
    "2:",
    "cmp r8, 512",
    "jb 8f",
    "prefetcht0 [rdx + 256]",
    "prefetcht0 [rdx + 384]",
    "8:",
    "vmovdqu ymm0, [rdx]",
    "vmovdqu ymm1, [rdx + 32]",
    "vmovdqu ymm2, [rdx + 64]",
    "vmovdqu ymm3, [rdx + 96]",
    "vmovdqu [rcx], ymm0",
    "vmovdqu [rcx + 32], ymm1",
    "vmovdqu [rcx + 64], ymm2",
    "vmovdqu [rcx + 96], ymm3",
    "vmovdqu ymm0, [rdx + 128]",
    "vmovdqu ymm1, [rdx + 160]",
    "vmovdqu ymm2, [rdx + 192]",
    "vmovdqu ymm3, [rdx + 224]",
    "vmovdqu [rcx + 128], ymm0",
    "vmovdqu [rcx + 160], ymm1",
    "vmovdqu [rcx + 192], ymm2",
    "vmovdqu [rcx + 224], ymm3",
    "add rdx, 256",
    "add rcx, 256",
    "sub r8, 256",
    "cmp r8, 256",
    "jae 2b",
    "test r8, r8",
    "jz 6f",
    "3:",
    "test r8b, 128",
    "jz 4f",
    "vmovdqu ymm0, [rdx]",
    "vmovdqu ymm1, [rdx + 32]",
    "vmovdqu ymm2, [rdx + 64]",
    "vmovdqu ymm3, [rdx + 96]",
    "vmovdqu [rcx], ymm0",
    "vmovdqu [rcx + 32], ymm1",
    "vmovdqu [rcx + 64], ymm2",
    "vmovdqu [rcx + 96], ymm3",
    "add rdx, 128",
    "add rcx, 128",
    "4:",
    "test r8b, 64",
    "jz 5f",
    "vmovdqu ymm0, [rdx]",
    "vmovdqu ymm1, [rdx + 32]",
    "vmovdqu [rcx], ymm0",
    "vmovdqu [rcx + 32], ymm1",
    "add rdx, 64",
    "add rcx, 64",
    "5:",
    "test r8b, 32",
    "jz 7f",
    "vmovdqu ymm0, [rdx]",
    "vmovdqu [rcx], ymm0",
    "add rdx, 32",
    "add rcx, 32",
    "7:",
    "and r8, 31",
    "jz 6f",
    "vmovdqu ymm0, [rdx + r8 - 32]",
    "vmovdqu [rcx + r8 - 32], ymm0",
    "6:",
    "vzeroupper",
    ".globl coroq_read_in_place_avx2_end",
    "coroq_read_in_place_avx2_end:",
    "xor eax, eax",
    "ret",
    ".globl coroq_read_in_place_avx2_fault",
    "coroq_read_in_place_avx2_fault:",
    "vzeroupper",
    "mov eax, 1",
    "ret",
    ".seh_endproc",
);

#[cfg(target_arch = "x86_64")]
unsafe extern "C" {
    fn coroq_read_in_place(dst: *mut u8, src: *const u8, len: usize) -> u32;
    fn coroq_read_in_place_avx2(dst: *mut u8, src: *const u8, len: usize) -> u32;
    static coroq_read_in_place_at: u8;
    static coroq_read_in_place_end: u8;
    static coroq_read_in_place_fault: u8;
    static coroq_read_in_place_avx2_at: u8;
    static coroq_read_in_place_avx2_end: u8;
    static coroq_read_in_place_avx2_fault: u8;
}

#[cfg(target_arch = "x86_64")]
fn sse2_cutoff(value: Option<&str>, avx2: bool) -> usize {
    if !avx2 {
        return usize::MAX;
    }
    value.and_then(|v| v.trim().parse().ok()).unwrap_or(256).max(64)
}

#[cfg(target_arch = "x86_64")]
fn wide_copy_cutoff() -> usize {
    let asked = std::env::var("COROQ_SAFECOPY_SSE2_CUTOFF").ok();
    let avx2 = std::arch::is_x86_feature_detected!("avx2");
    let cutoff = sse2_cutoff(asked.as_deref(), avx2);
    tracing::info!(
        avx2,
        cutoff_bytes = if cutoff == usize::MAX { 0 } else { cutoff },
        "in-place reads: 256-byte AVX2 blocks from the cutoff, SSE2 below (COROQ_SAFECOPY_SSE2_CUTOFF)"
    );
    cutoff
}

#[cfg(target_arch = "x86_64")]
#[inline]
unsafe fn read_in_place(dst: *mut u8, src: *const u8, len: usize) -> u32 {
    static CUTOFF: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let cutoff = *CUTOFF.get_or_init(wide_copy_cutoff);
    if len >= cutoff {
        unsafe { coroq_read_in_place_avx2(dst, src, len) }
    } else {
        unsafe { coroq_read_in_place(dst, src, len) }
    }
}

#[cfg(target_arch = "x86_64")]
fn install() {
    use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, EXCEPTION_IN_PAGE_ERROR, NTSTATUS};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    unsafe extern "system" fn on_fault(info: *mut EXCEPTION_POINTERS) -> i32 {
        unsafe {
            let r = &*(*info).ExceptionRecord;
            let code = r.ExceptionCode;
            if code != EXCEPTION_ACCESS_VIOLATION as NTSTATUS && code != EXCEPTION_IN_PAGE_ERROR as NTSTATUS {
                return EXCEPTION_CONTINUE_SEARCH;
            }
            let context = &mut *(*info).ContextRecord;
            let rip = context.Rip as usize;
            let at = std::ptr::addr_of!(coroq_read_in_place_at) as usize;
            let end = std::ptr::addr_of!(coroq_read_in_place_end) as usize;
            let avx2_at = std::ptr::addr_of!(coroq_read_in_place_avx2_at) as usize;
            let avx2_end = std::ptr::addr_of!(coroq_read_in_place_avx2_end) as usize;
            if rip >= at && rip < end {
                context.Rip = std::ptr::addr_of!(coroq_read_in_place_fault) as u64;
                return EXCEPTION_CONTINUE_EXECUTION;
            }
            if rip >= avx2_at && rip < avx2_end {
                context.Rip = std::ptr::addr_of!(coroq_read_in_place_avx2_fault) as u64;
                return EXCEPTION_CONTINUE_EXECUTION;
            }
            EXCEPTION_CONTINUE_SEARCH
        }
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        AddVectoredExceptionHandler(1, Some(on_fault));
    });
}

pub(crate) static NOT_IN_PLACE: [[std::sync::atomic::AtomicU64; 2]; 6] =
    [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; 6];

pub(crate) fn not_in_place(why: usize, len: usize) {
    super::census_paths::fallback(why);
    NOT_IN_PLACE[why][0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    NOT_IN_PLACE[why][1].fetch_add(len as u64, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) mod how {
    pub(crate) const VIEWS: u8 = 0;
    pub(crate) const GUARDS: u8 = 1;
    #[cfg(feature = "diagnostics")]
    pub(crate) const CARD: u8 = 2;
    pub(crate) const TITLE_DST: u8 = 3;
    pub(crate) const NOT_SHOWN: u8 = 4;
    pub(crate) const CHANGING: u8 = 5;
    pub(crate) const FAULTED: u8 = 6;
    pub(crate) const HEAPS: u8 = 7;
    pub(crate) const NONE: u8 = 8;
    #[cfg(feature = "diagnostics")]
    pub(crate) const N: usize = 9;
}

const NOT_STEP: u8 = u8::MAX;

thread_local! {
    static STEP: std::cell::Cell<u8> = const { std::cell::Cell::new(NOT_STEP) };
}

pub(crate) struct Step(());

impl Step {
    #[cfg(feature = "diagnostics")]
    pub(crate) fn how(&self) -> u8 {
        STEP.with(|s| s.get())
    }
}

impl Drop for Step {
    fn drop(&mut self) {
        STEP.with(|s| s.set(NOT_STEP));
    }
}

pub(crate) fn step() -> Step {
    STEP.with(|s| s.set(how::NONE));
    Step(())
}

pub(crate) fn step_read(how: u8) {
    STEP.with(|s| {
        if s.get() == how::NONE {
            s.set(how);
        }
    });
}

#[cfg(feature = "diagnostics")]
static STEPS: [[[std::sync::atomic::AtomicU64; 2]; how::N]; crate::host::StepFrom::N] =
    [const { [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; how::N] }; crate::host::StepFrom::N];

#[cfg(feature = "diagnostics")]
pub(crate) fn count_step(from: crate::host::StepFrom, how: u8, len: usize) {
    use std::sync::atomic::Ordering::Relaxed;
    let row = &STEPS[from as usize][usize::from(how).min(how::N - 1)];
    row[0].fetch_add(1, Relaxed);
    row[1].fetch_add(len as u64, Relaxed);
}

#[cfg(feature = "diagnostics")]
pub(crate) fn steps_line(frames: f64) {
    use std::sync::atomic::Ordering::Relaxed;
    for from in crate::host::StepFrom::ALL {
        let r: Vec<[f64; 2]> = STEPS[from as usize]
            .iter()
            .map(|r| [r[0].swap(0, Relaxed) as f64 / frames, r[1].swap(0, Relaxed) as f64 / 1e6 / frames])
            .collect();
        let (steps, mb) = r.iter().fold((0.0, 0.0), |(n, b), r| (n + r[0], b + r[1]));
        if steps == 0.0 {
            continue;
        }
        let kernel: f64 = [how::TITLE_DST, how::NOT_SHOWN, how::CHANGING, how::FAULTED]
            .iter()
            .map(|&h| r[usize::from(h)][0])
            .sum();
        let f = |h: u8| {
            let r = r[usize::from(h)];
            format!("{:.0} ({:.2} MB)", r[0], r[1])
        };
        tracing::debug!(
            "  copy and fill steps per frame, {}: {steps:.0} steps, {mb:.2} MB; in place by the runtime's views {}, \
             by the guards' rule {}, in a heap committed at its reservation {}; on the card {}; through the kernel {kernel:.0}: the destination title memory {}, \
             views not showing every byte {}, the runtime changing the mapping {}, the copy in place faulted {}; \
             no read {}",
            from.name(),
            f(how::VIEWS),
            f(how::GUARDS),
            f(how::HEAPS),
            f(how::CARD),
            f(how::TITLE_DST),
            f(how::NOT_SHOWN),
            f(how::CHANGING),
            f(how::FAULTED),
            f(how::NONE),
        );
    }
}

pub(crate) fn copy_known(src: *const u8, dst: *mut u8, len: usize) -> bool {
    crate::tape::seen(src, len);
    if crate::memory::fed_heap::frame_pages::read(src as usize, dst, len) {
        return true;
    }
    #[cfg(target_arch = "x86_64")]
    {
        install();
        super::census_paths::direct(src, len, how::NONE, || unsafe { read_in_place(dst, src, len) == 0 })
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (src, dst, len);
        false
    }
}

pub(crate) fn read(src: *const u8, dst: *mut u8, len: usize) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        install();
        if crate::memory::regions::in_committed_heap(src as usize, len) {
            let done = crate::diag::vm_calls::timed(
                || super::census_paths::direct(src, len, how::HEAPS, || unsafe { read_in_place(dst, src, len) == 0 }),
                |_| crate::diag::vm_calls::Vm::ReadInPlace,
            );
            step_read(if done { how::HEAPS } else { how::FAULTED });
            return done;
        }
        let Some(_held) = crate::memory::watch::title_memory_reading_now(src as usize, len) else {
            not_in_place(2, len);
            step_read(how::CHANGING);
            return false;
        };
        let shown = crate::textures::views::title_pages::shown(src as usize, len);
        let taken = if shown {
            how::VIEWS
        } else {
            let why = crate::memory::watch::read_only_why(src as usize, len);
            if why != 0 {
                not_in_place(2 + usize::from(why), len);
                step_read(how::NOT_SHOWN);
                return false;
            }
            how::GUARDS
        };
        let done = crate::diag::vm_calls::timed(
            || super::census_paths::direct(src, len, taken, || unsafe { read_in_place(dst, src, len) == 0 }),
            |_| crate::diag::vm_calls::Vm::ReadInPlace,
        );
        step_read(if done { taken } else { how::FAULTED });
        done
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (src, dst, len);
        false
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod copy_tests {
    use super::*;

    #[test]
    fn overlapping_tail_exact_0_to_260_and_page_boundaries() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualProtect,
        };
        const PAGE: usize = 4096;
        let src: Vec<u8> = (0..2 * PAGE).map(|i| (i ^ (i >> 8)) as u8).collect();
        let mut dst = [0xcc; PAGE + 66];
        let mut expected = dst;
        install();
        for len in (0..=260).chain([PAGE - 1, PAGE, PAGE + 1]) {
            for from in 0..32 {
                for to in 1..=32 {
                    let span = len + 65;
                    expected[..span].fill(0xcc);
                    expected[to..to + len].copy_from_slice(&src[from..from + len]);
                    dst[..span].fill(0xcc);
                    assert_eq!(unsafe { read_in_place(dst[to..].as_mut_ptr(), src[from..].as_ptr(), len) }, 0);
                    assert_eq!(&dst[..span], &expected[..span], "{len} {from} {to}");
                    if len >= 64 {
                        dst[..span].fill(0xcc);
                        assert_eq!(unsafe { coroq_read_in_place(dst[to..].as_mut_ptr(), src[from..].as_ptr(), len) }, 0);
                        assert_eq!(&dst[..span], &expected[..span], "SSE2 {len} {from} {to}");
                    }
                }
            }
        }
        let base = unsafe { VirtualAlloc(std::ptr::null(), 3 * PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) }.cast::<u8>();
        assert!(!base.is_null());
        let mut old = 0;
        unsafe {
            std::ptr::copy_nonoverlapping(src.as_ptr(), base, src.len());
            assert_ne!(VirtualProtect(base.add(src.len()).cast(), PAGE, PAGE_NOACCESS, &mut old), 0);
        }
        for len in (1..=260).chain([PAGE - 1, PAGE, PAGE + 1]) {
            let offset = src.len() - len;
            let start = base.wrapping_add(offset);
            assert_eq!(unsafe { read_in_place(dst.as_mut_ptr(), start.wrapping_add(1), len) }, 1);
            assert_eq!(unsafe { read_in_place(dst.as_mut_ptr(), start, len) }, 0);
            assert_eq!(&dst[..len], &src[offset..]);
        }
        assert_ne!(unsafe { VirtualFree(base.cast(), 0, MEM_RELEASE) }, 0);
    }
}
