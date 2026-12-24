// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, HANDLE};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD, ReadProcessMemory};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn WriteFile(file: HANDLE, bytes: *const u8, len: u32, written: *mut u32, overlapped: *mut std::ffi::c_void) -> i32;
}

const SWITCH: &str = "COROQ_STALE_JOB_GUARD";
const TITLE_HASH: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const TEST_RVA: usize = 0x27_EFB1;
const FAULT_RVA: usize = 0x27_EFBE;
const RESUME_RVA: usize = 0x27_EFC1;
const SITE_CODE: [u8; 16] = [
    0x41, 0x83, 0x7F, 0x0C, 0x03, 0x74, 0x09, 0x49, 0x8B, 0x07, 0x4C, 0x89, 0xF9, 0xFF, 0x50, 0x08,
];
const RDATA_RVA: usize = 0x5F4_1000;
const RDATA_BYTES: usize = 0x8A_0C0C;
const LOCK_CALL_RVA: usize = 0x27_EFAC;
const LOCK_CALL: [u8; 5] = [0xE8, 0x8F, 0x5B, 0xD8, 0xFF];
const LOCK_FN_RVA: usize = 0x4B40;
const AFTER_UNLOCK_RVA: usize = 0x27_EFC9;

static GUARD_BASE: AtomicUsize = AtomicUsize::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static RDATA_LO: AtomicU64 = AtomicU64::new(0);
static RDATA_LEN: AtomicU64 = AtomicU64::new(RDATA_BYTES as u64);
static LOCK_FN: AtomicU64 = AtomicU64::new(0);
static AFTER_UNLOCK: AtomicU64 = AtomicU64::new(0);
static LOCK_SKIPS: AtomicU64 = AtomicU64::new(0);

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub fn stale_job_guard(hash: &str, base: usize) {
    if !asked(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("stale job guard: off ({SWITCH}=0)");
        return;
    }
    if enable(hash, base) {
        tracing::info!(
            "stale job guard: a job whose object was destroyed while it was queued is skipped, before its lock and at \
             its call ({SWITCH}=0: off)"
        );
    }
}

fn enable(hash: &str, base: usize) -> bool {
    let enabled = hash == TITLE_HASH && matches_image(base);
    GUARD_BASE.store(if enabled { base } else { 0 }, Ordering::Relaxed);
    if enabled {
        check_before_lock(base);
    }
    enabled
}

#[unsafe(naked)]
extern "system" fn lock_or_skip(_lock: usize) {
    core::arch::naked_asm!(
        "mov rax, [rcx - 0x10]",
        "sub rax, [rip + {lo}]",
        "cmp rax, [rip + {len}]",
        "jb 2f",
        "lock inc qword ptr [rip + {skips}]",
        "mov rax, [rip + {after}]",
        "mov [rsp], rax",
        "ret",
        "2:",
        "jmp qword ptr [rip + {lock}]",
        lo = sym RDATA_LO,
        len = sym RDATA_LEN,
        skips = sym LOCK_SKIPS,
        after = sym AFTER_UNLOCK,
        lock = sym LOCK_FN,
    )
}

fn check_before_lock(base: usize) {
    RDATA_LO.store((base + RDATA_RVA) as u64, Ordering::Relaxed);
    RDATA_LEN.store(RDATA_BYTES as u64, Ordering::Relaxed);
    LOCK_FN.store((base + LOCK_FN_RVA) as u64, Ordering::Relaxed);
    AFTER_UNLOCK.store((base + AFTER_UNLOCK_RVA) as u64, Ordering::Release);
    match unsafe { crate::detour::call_site(base + LOCK_CALL_RVA, &LOCK_CALL, lock_or_skip as *const () as usize) } {
        Ok(()) => {
            tracing::info!("stale job guard: a job's object is checked before its lock is taken");
            let _ = std::thread::Builder::new().name("coroq-stale-jobs".into()).spawn(|| {
                let mut said = 0;
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    let now = LOCK_SKIPS.load(Ordering::Relaxed);
                    if now != said {
                        tracing::warn!(
                            skipped = now,
                            "stale job guard: jobs on destroyed objects skipped before their lock"
                        );
                        said = now;
                    }
                }
            });
        }
        Err(e) => tracing::warn!("stale job guard: the check before the lock is not in place: {e}"),
    }
}

fn matches_image(base: usize) -> bool {
    base != 0 && base.checked_add(TEST_RVA).and_then(read) == Some(SITE_CODE)
}

fn read<const N: usize>(address: usize) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    let mut copied = 0;
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), address as *const _, bytes.as_mut_ptr().cast(), N, &mut copied)
    };
    (ok != 0 && copied == N).then_some(bytes)
}

pub(crate) fn recover(fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let base = GUARD_BASE.load(Ordering::Relaxed);
    if base == 0 {
        return false;
    }
    recover_for(base, fault, ctx)
}

fn recover_for(base: usize, fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let vtable = ctx.Rax as usize;
    let in_rdata = vtable.wrapping_sub(base + RDATA_RVA) < RDATA_BYTES;
    if fault.ExceptionCode != EXCEPTION_ACCESS_VIOLATION
        || fault.ExceptionFlags != 0
        || fault.NumberParameters != 2
        || fault.ExceptionInformation[0] != 0
        || fault.ExceptionInformation[1] != vtable.wrapping_add(8)
        || base.checked_add(FAULT_RVA) != Some(ctx.Rip as usize)
        || fault.ExceptionAddress as usize != ctx.Rip as usize
        || ctx.Rcx != ctx.R15
        || in_rdata
        || !matches_image(base)
    {
        return false;
    }
    ctx.Rip = (base + RESUME_RVA) as u64;
    let n = SKIPPED.fetch_add(1, Ordering::Relaxed) + 1;
    if n <= 20 || n.is_power_of_two() {
        let mut line = Line::default();
        let _ = writeln!(
            line,
            "Indica: stale job guard: skipped a job's call on a destroyed object {:#x} (vtable word {vtable:#x}), number \
             {n} ({SWITCH}=0: off)",
            ctx.R15,
        );
        line.to_stderr();
    }
    true
}

struct Line {
    bytes: [u8; 256],
    len: usize,
}

impl Default for Line {
    fn default() -> Self {
        Self { bytes: [0; 256], len: 0 }
    }
}

impl std::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let room = self.bytes.len() - self.len;
        let n = s.len().min(room);
        self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

impl Line {
    fn to_stderr(&self) {
        let mut written = 0;
        unsafe {
            let handle = GetStdHandle(STD_ERROR_HANDLE);
            WriteFile(handle, self.bytes.as_ptr(), self.len as u32, &mut written, std::ptr::null_mut());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[unsafe(naked)]
    extern "system" fn worker(_lock: usize) -> u32 {
        core::arch::naked_asm!(
            "sub rsp, 0x28",
            "call {hook}",
            "mov eax, 1",
            "add rsp, 0x28",
            "ret",
            hook = sym lock_or_skip,
        )
    }

    #[unsafe(naked)]
    extern "system" fn after_unlock() {
        core::arch::naked_asm!("mov eax, 2", "add rsp, 0x28", "ret")
    }

    #[unsafe(naked)]
    extern "system" fn lock(_lock: usize) {
        core::arch::naked_asm!("lock inc qword ptr [rcx + 8]", "ret")
    }

    #[test]
    fn a_destroyed_object_is_skipped_before_its_lock() {
        let rdata = [0u64; 4];
        let live_vtable = rdata.as_ptr() as u64 + 8;
        RDATA_LO.store(rdata.as_ptr() as u64, Ordering::Relaxed);
        RDATA_LEN.store(32, Ordering::Relaxed);
        LOCK_FN.store(lock as *const () as u64, Ordering::Relaxed);
        AFTER_UNLOCK.store(after_unlock as *const () as u64, Ordering::Relaxed);
        for (vtable, expected, locks) in [(live_vtable, 1, 1), (0, 2, 0), (0xFFFF_FFFF_0000_0000, 2, 0)] {
            let mut object = [vtable, 0, 0, 0];
            let before = LOCK_SKIPS.load(Ordering::Relaxed);
            assert_eq!(worker(object.as_mut_ptr() as usize + 0x10), expected);
            assert_eq!(unsafe { std::ptr::read_volatile(&object[3]) }, locks);
            assert_eq!(LOCK_SKIPS.load(Ordering::Relaxed) - before, 1 - locks);
        }
    }

    #[test]
    fn recovers_only_the_destroyed_object_call() {
        let mut image = vec![0u8; RDATA_RVA + 16];
        image[TEST_RVA..TEST_RVA + SITE_CODE.len()].copy_from_slice(&SITE_CODE);
        let base = image.as_ptr() as usize;
        assert!(!enable("other image", base));
        assert!(matches_image(base));

        let mut ctx: CONTEXT = unsafe { std::mem::zeroed() };
        let mut fault: EXCEPTION_RECORD = unsafe { std::mem::zeroed() };
        let reset = |ctx: &mut CONTEXT, fault: &mut EXCEPTION_RECORD, vtable: u64| {
            ctx.Rip = (base + FAULT_RVA) as u64;
            ctx.Rax = vtable;
            ctx.Rcx = 0x1_4756_2750;
            ctx.R15 = 0x1_4756_2750;
            fault.ExceptionCode = EXCEPTION_ACCESS_VIOLATION;
            fault.ExceptionFlags = 0;
            fault.ExceptionAddress = ctx.Rip as *mut _;
            fault.NumberParameters = 2;
            fault.ExceptionInformation[0] = 0;
            fault.ExceptionInformation[1] = vtable.wrapping_add(8) as usize;
        };

        for vtable in [0, 0xFFFF_FFFF_0000_0000] {
            reset(&mut ctx, &mut fault, vtable);
            assert!(recover_for(base, &fault, &mut ctx));
            assert_eq!(ctx.Rip as usize, base + RESUME_RVA);
        }

        reset(&mut ctx, &mut fault, (base + RDATA_RVA + 8) as u64);
        assert!(!recover_for(base, &fault, &mut ctx));
        reset(&mut ctx, &mut fault, 0);
        ctx.Rip += 1;
        fault.ExceptionAddress = ctx.Rip as *mut _;
        assert!(!recover_for(base, &fault, &mut ctx));
        reset(&mut ctx, &mut fault, 0);
        fault.ExceptionInformation[0] = 1;
        assert!(!recover_for(base, &fault, &mut ctx));
        reset(&mut ctx, &mut fault, 0);
        fault.ExceptionInformation[1] = 0x20;
        assert!(!recover_for(base, &fault, &mut ctx));
        reset(&mut ctx, &mut fault, 0);
        ctx.Rcx = 1;
        assert!(!recover_for(base, &fault, &mut ctx));
        reset(&mut ctx, &mut fault, 0);
        image[TEST_RVA] ^= 1;
        assert!(!recover_for(base, &fault, &mut ctx));
    }

    #[test]
    fn the_switch_reads_zero_as_off() {
        assert!(asked(None));
        assert!(asked(Some("1")));
        assert!(!asked(Some("0")));
        assert!(!asked(Some(" 0 ")));
    }
}
