// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ptr::null;

use anyhow::bail;
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{self as memory, MEM_COMMIT, MEM_RESERVE, PAGE_PROTECTION_FLAGS, VirtualAlloc};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const GRANULE: usize = 0x1_0000;
const PAGE: usize = 0x1000;
const ROUNDS: usize = 16_384;
const LARGEST_IMAGE: usize = 1 << 30;

pub(crate) fn alloc_near_bytes(base: usize, size: usize, len: usize) -> anyhow::Result<*mut u8> {
    if size >= LARGEST_IMAGE {
        bail!("image too large for a page of ours within rel32 reach");
    }
    let try_at = |at: usize| {
        let got = unsafe { VirtualAlloc(at as *const _, len, MEM_COMMIT | MEM_RESERVE, memory::PAGE_READWRITE) };
        (!got.is_null()).then_some(got.cast::<u8>())
    };
    near_addresses(base, size, len)
        .find_map(try_at)
        .ok_or_else(|| anyhow::anyhow!("no free page near the image"))
}

fn near_addresses(base: usize, size: usize, len: usize) -> impl Iterator<Item = usize> {
    let below_first = (base - base % GRANULE).checked_sub(len.next_multiple_of(GRANULE));
    let above_first = base.checked_add(size).and_then(|end| end.checked_next_multiple_of(GRANULE));
    (0..ROUNDS)
        .flat_map(move |k| {
            let step = k * GRANULE;
            [below_first.and_then(|b| b.checked_sub(step)), above_first.and_then(|a| a.checked_add(step))]
        })
        .flatten()
        .filter(move |&at| at >= GRANULE && within_reach(at, len, base, size))
}

fn within_reach(at: usize, len: usize, base: usize, size: usize) -> bool {
    let (Some(end), Some(image_end)) = (at.checked_add(len), base.checked_add(size)) else {
        return false;
    };
    end.max(image_end) - at.min(base) <= i32::MAX as usize
}

pub(crate) fn alloc_near_page(base: usize, size: usize) -> anyhow::Result<*mut u8> {
    alloc_near_bytes(base, size, PAGE)
}

pub(crate) enum BlockError {
    Commit(std::io::Error),
    Protect(std::io::Error),
}

pub(crate) fn executable_block(len: usize, fill: impl FnOnce(&mut [u8])) -> Result<usize, BlockError> {
    let len = len.max(1).next_multiple_of(PAGE);
    let block = unsafe { VirtualAlloc(null(), len, MEM_COMMIT | MEM_RESERVE, memory::PAGE_READWRITE) };
    if block.is_null() {
        return Err(BlockError::Commit(std::io::Error::last_os_error()));
    }
    fill(unsafe { std::slice::from_raw_parts_mut(block.cast::<u8>(), len) });
    unsafe { seal(block as usize, len) }.map_err(BlockError::Protect)?;
    Ok(block as usize)
}

pub(crate) unsafe fn reprotect(start: usize, len: usize, to: PAGE_PROTECTION_FLAGS) -> std::io::Result<PAGE_PROTECTION_FLAGS> {
    let mut had = 0;
    match unsafe { memory::VirtualProtect(start as *const _, len, to, &mut had) } {
        0 => Err(std::io::Error::last_os_error()),
        _ => Ok(had),
    }
}

fn refresh(start: usize, len: usize) {
    unsafe { FlushInstructionCache(GetCurrentProcess(), start as *const _, len) };
}

pub(crate) unsafe fn seal(start: usize, len: usize) -> std::io::Result<()> {
    unsafe { reprotect(start, len, memory::PAGE_EXECUTE_READ) }?;
    refresh(start, len);
    Ok(())
}

pub(crate) unsafe fn while_writable<R>(start: usize, len: usize, change: impl FnOnce() -> R) -> std::io::Result<R> {
    let had = unsafe { reprotect(start, len, memory::PAGE_EXECUTE_READWRITE) }?;
    let result = change();
    let _ = unsafe { reprotect(start, len, had) };
    refresh(start, len);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{GRANULE, PAGE, alloc_near_bytes, near_addresses};

    const HIGH_BASE: usize = 0x7fff_f4f8_0000;
    const USER_END: usize = 0x7fff_ffff_0000;
    const IMAGE: usize = 0x0640_0000;

    #[test]
    fn near_addresses_are_beside_the_image_and_within_reach() {
        for (base, size, len) in [
            (HIGH_BASE, IMAGE, PAGE),
            (HIGH_BASE, IMAGE, 0x2_0000),
            (0x1_4000_0000, IMAGE, PAGE),
            (0x1_4000_1234, 0x3000, 0x1_8000),
            (0x2_0000, 0x1000, PAGE),
        ] {
            let all: Vec<usize> = near_addresses(base, size, len).collect();
            assert!(!all.is_empty(), "{base:#x}");
            assert!(all[0] + len <= base || all[0] >= base + size, "{base:#x}: the nearest first");
            for &at in &all {
                assert!(at >= GRANULE && at % GRANULE == 0, "{at:#x}");
                assert!(at + len <= base || at >= base + size, "{at:#x} overlaps the image at {base:#x}");
                let (low, high) = (at.min(base), (at + len).max(base + size));
                assert!(high - low <= i32::MAX as usize, "{at:#x} is out of reach of {base:#x}");
            }
        }
    }

    #[test]
    fn a_low_image_never_offers_the_null_page() {
        let all: Vec<usize> = near_addresses(2 * GRANULE, PAGE, PAGE).collect();
        assert_eq!(all.first(), Some(&GRANULE));
        assert!(all.iter().all(|&at| at >= GRANULE));
        assert_eq!(all.iter().filter(|&&at| at < 2 * GRANULE).count(), 1);
    }

    #[test]
    fn an_image_at_the_top_of_the_address_space_is_served_from_below() {
        let top = USER_END - 0x2_0000;
        let usable: Vec<usize> = near_addresses(top, 0x2_0000, PAGE).filter(|&at| at + PAGE <= USER_END).collect();
        assert!(!usable.is_empty() && usable.iter().all(|&at| at < top), "nothing fits above: {:#x?}", usable.first());
    }

    #[test]
    fn a_block_near_a_high_image_is_allocated_within_reach() {
        use windows_sys::Win32::System::Memory::{MEM_RELEASE, VirtualFree};
        let at = alloc_near_bytes(HIGH_BASE, IMAGE, PAGE).expect("memory near the image") as usize;
        assert!(at + PAGE <= HIGH_BASE || at >= HIGH_BASE + IMAGE);
        assert!((at + PAGE).max(HIGH_BASE + IMAGE) - at.min(HIGH_BASE) <= i32::MAX as usize);
        unsafe {
            (at as *mut u8).write_volatile(0xc3);
            assert_eq!((at as *const u8).read_volatile(), 0xc3);
            assert_ne!(VirtualFree(at as *mut _, 0, MEM_RELEASE), 0);
        }
    }
}
