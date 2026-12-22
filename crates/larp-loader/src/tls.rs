//! Static TLS of an executable mapped as a DLL.
//!
//! An exe always gets TLS index 0, so title code reaches its thread-local
//! block as `mov r64, gs:[0x58]` (the thread's TLS array) followed by
//! `[r64]`, without reading `_tls_index`. Mapped as a DLL, the image gets
//! another index. Every such load is turned into a call to a thunk that
//! yields `&array[index]` instead, and the image's `_tls_index` (which CRT
//! code does read, and adds to the array pointer) is set to 0.

use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};

use anyhow::{Result, bail};
use larp_pe::ImageInfo;
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READWRITE,
    VirtualAlloc, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const TLS64_ADDRESS_OF_INDEX: usize = 16;
/// `mov r64, gs:[0x58]` is `65 REX 8B ModRM 25 58 00 00 00`.
const LOAD_LEN: usize = 9;
const THUNK_SIZE: usize = 32;

/// The TLS index the OS gave the title's image (`u32::MAX`: none yet).
static TITLE_INDEX: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// One TLS load [`redirect`] changed: the bytes before and after the rewrite.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rewrite {
    at: usize,
    original: Box<[u8]>,
    written: Box<[u8]>,
}

/// Rewrites made while mapping the title, sorted by address.
static REWRITES: Mutex<Vec<Rewrite>> = Mutex::new(Vec::new());

/// `live` (mapped at `at`) with every recorded TLS rewrite whose written bytes
/// still stand put back to its original bytes.
fn before_rewrites(at: usize, live: &[u8], log: &[Rewrite]) -> Vec<u8> {
    let end = at + live.len();
    let mut view = live.to_vec();
    let first = log.partition_point(|r| r.at + r.written.len() <= at);
    for r in log[first..].iter().take_while(|r| r.at < end) {
        let (lo, hi) = (r.at.max(at), (r.at + r.written.len()).min(end));
        let (logged, here) = (lo - r.at..hi - r.at, lo - at..hi - at);
        if live[here.clone()] == r.written[logged.clone()] {
            view[here].copy_from_slice(&r.original[logged]);
        }
    }
    view
}

/// The title's code at `at` as its image held it before [`redirect`] rewrote
/// its static-TLS loads, read from the current `live` bytes there.
pub fn title_code_before_tls(at: usize, live: &[u8]) -> Vec<u8> {
    before_rewrites(at, live, &REWRITES.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The slot of the thread's TLS array that holds the title's static TLS
/// block (`gs:[0x58]` then `[index]`): what the title's `[gs:58h][0]`
/// reads once its loads are redirected. `None` before the image is mapped,
/// or if it has no static TLS.
pub fn title_tls_index() -> Option<u32> {
    let index = TITLE_INDEX.load(std::sync::atomic::Ordering::Relaxed);
    (index != u32::MAX).then_some(index)
}

/// Redirects the image's TLS-array loads if the OS gave it an index other
/// than 0. Returns the number of loads patched.
///
/// # Safety
/// `base` is the image `info` describes, mapped and not yet running.
pub(crate) unsafe fn redirect(base: usize, info: &ImageInfo) -> Result<usize> {
    let Some(tls) = &info.tls else { return Ok(0) };
    // SAFETY: the TLS directory and the index it points to are in the image;
    // the OS relocated the pointer and wrote the index.
    let index_at = unsafe {
        ((base + tls.directory_rva as usize + TLS64_ADDRESS_OF_INDEX) as *const usize).read()
    } as *mut u32;
    // SAFETY: as above.
    let index = unsafe { index_at.read() };
    TITLE_INDEX.store(index, std::sync::atomic::Ordering::Relaxed);
    if index == 0 {
        return Ok(0);
    }
    let thunks = thunks(near(base, info.size_of_image as usize)?, index)?;
    let mut patched = 0;
    let mut log = Vec::new();
    for section in info
        .sections
        .iter()
        .filter(|s| s.characteristics & SCN_MEM_EXECUTE != 0)
    {
        let start = base + section.rva as usize;
        let len = section.virtual_size as usize;
        let mut old = 0;
        // SAFETY: the section is part of the mapped image.
        if unsafe { VirtualProtect(start as _, len, PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
            bail!(
                "VirtualProtect(code) failed: {}",
                std::io::Error::last_os_error()
            );
        }
        // SAFETY: writable now, and no title code runs yet.
        let code = unsafe { std::slice::from_raw_parts_mut(start as *mut u8, len) };
        patched += patch(code, start, thunks, &mut log);
        // SAFETY: restoring the protection we changed; flushing our own code.
        unsafe {
            VirtualProtect(start as _, len, old, &mut old);
            FlushInstructionCache(GetCurrentProcess(), start as _, len);
        }
    }
    // SAFETY: see `index_at`; `.data` is writable.
    unsafe { index_at.write(0) };
    log.sort_unstable_by_key(|r| r.at);
    *REWRITES.lock().unwrap_or_else(PoisonError::into_inner) = log;
    tracing::debug!(index, patched, "static TLS: redirected");
    Ok(patched)
}

/// Rewrites each `mov r64, gs:[0x58]` in `code` (at address `at`) as
/// `call thunks[r]; nop4`. `thunks` must be within 2 GiB of `code`.
fn patch(code: &mut [u8], at: usize, thunks: usize, log: &mut Vec<Rewrite>) -> usize {
    let mut count = 0;
    let mut i = 0;
    while i + LOAD_LEN <= code.len() {
        let c = &code[i..i + LOAD_LEN];
        let rex = c[1];
        let reg = usize::from((c[3] >> 3) & 7) | if rex & 4 != 0 { 8 } else { 0 };
        // shortcut: a byte match, not a decode. In the title all
        // 53,246 hits are instruction starts and none is missed (checked
        // against a full disassembly); decode .text if a title shows one.
        if c[0] == 0x65
            && (rex == 0x48 || rex == 0x4C)
            && c[2] == 0x8B
            && c[3] & 0xC7 == 0x04
            && c[4..] == [0x25, 0x58, 0, 0, 0]
            && reg != 4
        {
            let original = c.to_vec().into_boxed_slice();
            let rel = (thunks + reg * THUNK_SIZE) as i64 - (at + i + 5) as i64;
            code[i] = 0xE8;
            code[i + 1..i + 5].copy_from_slice(&(rel as i32).to_le_bytes());
            code[i + 5..i + 9].copy_from_slice(&[0x0F, 0x1F, 0x40, 0x00]);
            log.push(Rewrite {
                at: at + i,
                original,
                written: code[i..i + LOAD_LEN].to_vec().into_boxed_slice(),
            });
            count += 1;
            i += LOAD_LEN;
        } else {
            i += 1;
        }
    }
    count
}

/// Fills `block` with one thunk per register: `mov r, gs:[0x58];
/// lea r, [r + index * 8]; ret` (flags untouched, like the load it replaces).
fn thunks(block: *mut u8, index: u32) -> Result<usize> {
    let disp = (index * 8).to_le_bytes();
    for reg in 0..16u8 {
        let (r, low) = (reg >> 3, reg & 7);
        let mut code = vec![0x65, 0x48 | r << 2, 0x8B, low << 3 | 4, 0x25, 0x58, 0, 0, 0];
        code.extend([0x48 | r << 2 | r, 0x8D, 0x80 | low << 3 | low]);
        if low == 4 {
            code.push(0x24); // SIB: [r12 + disp32]
        }
        code.extend(disp);
        code.push(0xC3);
        // SAFETY: `block` holds 16 thunks and is still writable.
        unsafe {
            std::ptr::copy_nonoverlapping(
                code.as_ptr(),
                block.add(usize::from(reg) * THUNK_SIZE),
                code.len(),
            )
        };
    }
    let mut old = 0;
    // SAFETY: `block` is our allocation of one page.
    if unsafe { VirtualProtect(block as _, 4096, PAGE_EXECUTE_READ, &mut old) } == 0 {
        bail!(
            "VirtualProtect(TLS thunks) failed: {}",
            std::io::Error::last_os_error()
        );
    }
    Ok(block as usize)
}

/// One writable page within `rel32` reach of `[base, base + size)`. Leaked:
/// title code calls into it for the life of the process (these thunks, and
/// the blocks of `crate::detour`).
pub(crate) fn near(base: usize, size: usize) -> Result<*mut u8> {
    near_block(base, size, 4096)
}

/// `len` writable, zeroed bytes within `rel32` reach of `[base, base +
/// size)`, leaked like [`near`]'s page.
pub(crate) fn near_block(base: usize, size: usize, len: usize) -> Result<*mut u8> {
    const GRANULE: usize = 0x1_0000;
    // The search spans 1 GiB each side, so every call site stays in reach.
    if size >= 1 << 30 {
        bail!("image too large for a page of ours within rel32 reach");
    }
    let above = (base + size).next_multiple_of(GRANULE);
    for k in 0..(1usize << 14) {
        for hint in [
            base.checked_sub(len.next_multiple_of(GRANULE) + k * GRANULE),
            Some(above + k * GRANULE),
        ] {
            let Some(hint) = hint else { continue };
            // SAFETY: a fresh allocation at a free address, or null.
            let p = unsafe {
                VirtualAlloc(
                    hint as *const c_void,
                    len,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_READWRITE,
                )
            };
            if !p.is_null() {
                return Ok(p.cast());
            }
        }
    }
    bail!("no free page near the image")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn before_rewrites_restores_only_intact_recorded_loads() {
        let original = [0x65, 0x48, 0x8B, 0x14, 0x25, 0x58, 0, 0, 0, 0x90];
        let mut live = original;
        let mut log = Vec::new();
        assert_eq!(patch(&mut live, 0x1000, 0x2000_0000, &mut log), 1);
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].at, 0x1000);
        assert_eq!(log[0].original.as_ref(), &original[..LOAD_LEN]);
        assert_eq!(log[0].written.as_ref(), &live[..LOAD_LEN]);
        assert_ne!(live, original);
        assert_eq!(before_rewrites(0x1000, &live, &log), original);

        // Bytes changed again by someone else are not mistaken for our rewrite.
        let mut tampered = live;
        tampered[2] ^= 0xFF;
        assert_eq!(before_rewrites(0x1000, &tampered, &log), tampered);
        // A window starting partway through the load restores the covered bytes.
        assert_eq!(before_rewrites(0x1004, &live[4..], &log), original[4..]);
    }
}
