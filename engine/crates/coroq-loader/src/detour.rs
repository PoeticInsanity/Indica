// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const ABS_JMP_OPCODE: [u8; 6] = [0xFF, 0x25, 0, 0, 0, 0];
const ABS_JMP_LEN: usize = ABS_JMP_OPCODE.len() + 8;
const MAX_DISPLACED: usize = 19;
const DETOUR_ROOM: usize = (ABS_JMP_LEN + MAX_DISPLACED + ABS_JMP_LEN).next_multiple_of(16);
const CODE_PAGE_LEN: usize = 0x1000;
const SHARE_RADIUS: usize = 0x6000_0000;

static CODE_PAGES: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

#[derive(Debug, thiserror::Error)]
pub enum DetourError {
    #[error("a detour displaces 5 to {MAX_DISPLACED} bytes and a patch as many as it replaces, not {0}")]
    Length(usize),
    #[error("a displacement at {0} is not inside the displaced bytes")]
    Displacement(usize),
    #[error("the code at {0:#x} is not the code the hook was written for")]
    OtherCode(usize),
    #[error("no free page near {0:#x}")]
    NoRoom(usize),
    #[error("{0:#x} is out of reach of a 32-bit displacement")]
    Reach(usize),
    #[error("the code at {0:#x} cannot be made writable")]
    Protect(usize),
}

pub unsafe fn detour(
    target: usize,
    displaced: &[u8],
    rip_relative: &[usize],
    hook: usize,
    original: &AtomicUsize,
) -> Result<(), DetourError> {
    let len = displaced.len();
    if !(5..=MAX_DISPLACED).contains(&len) {
        return Err(DetourError::Length(len));
    }
    if let Some(&at) = rip_relative.iter().find(|&&at| at + 4 > len) {
        return Err(DetourError::Displacement(at));
    }
    if unsafe { std::slice::from_raw_parts(target as *const u8, len) } != displaced {
        return Err(DetourError::OtherCode(target));
    }
    let mut pages = CODE_PAGES.lock().unwrap_or_else(|e| e.into_inner());
    let serves = |&(page, used): &(usize, usize)| page.abs_diff(target) <= SHARE_RADIUS && used + DETOUR_ROOM <= CODE_PAGE_LEN;
    let index = match pages.iter().position(serves) {
        Some(index) => index,
        None => {
            let page = crate::tls::alloc_near_page(target, 0).map_err(|_| DetourError::NoRoom(target))?;
            pages.push((page as usize, 0));
            pages.len() - 1
        }
    };
    let (page, used) = pages[index];
    let relay = page + used;
    let copy = relay + ABS_JMP_LEN;

    let mut code = Vec::with_capacity(DETOUR_ROOM);
    code.extend_from_slice(&ABS_JMP_OPCODE);
    code.extend_from_slice(&(hook as u64).to_le_bytes());
    code.extend_from_slice(displaced);
    for &at in rip_relative {
        let field = ABS_JMP_LEN + at;
        let old = i32::from_le_bytes(code[field..field + 4].try_into().expect("four bytes"));
        let aimed = (target + at + 4).wrapping_add_signed(old as isize);
        let new = i32::try_from(aimed as i64 - (copy + at + 4) as i64)
            .map_err(|_| DetourError::Reach(aimed))?;
        code[field..field + 4].copy_from_slice(&new.to_le_bytes());
    }
    code.extend_from_slice(&ABS_JMP_OPCODE);
    code.extend_from_slice(&((target + len) as u64).to_le_bytes());
    let jump = i32::try_from(relay as i64 - (target + 5) as i64)
        .map_err(|_| DetourError::Reach(relay))?;

    unsafe {
        let mut old = 0u32;
        if VirtualProtect(page as *const _, CODE_PAGE_LEN, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(DetourError::Protect(page));
        }
        std::ptr::copy_nonoverlapping(code.as_ptr(), relay as *mut u8, code.len());
        VirtualProtect(page as *const _, CODE_PAGE_LEN, PAGE_EXECUTE_READ, &mut old);
        FlushInstructionCache(GetCurrentProcess(), relay as *const _, code.len());
        pages[index].1 = used + DETOUR_ROOM;
        original.store(copy, Ordering::Release);

        if VirtualProtect(target as *const _, len, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(DetourError::Protect(target));
        }
        let entry = std::slice::from_raw_parts_mut(target as *mut u8, len);
        entry[0] = 0xE9;
        entry[1..5].copy_from_slice(&jump.to_le_bytes());
        entry[5..].fill(0xCC);
        VirtualProtect(target as *const _, len, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), target as *const _, len);
    }
    tracing::trace!(
        target = format_args!("{target:#x}"),
        relay = format_args!("{relay:#x}"),
        hook = format_args!("{hook:#x}"),
        "detour: placed"
    );
    Ok(())
}

fn route_to_hook(target: usize, hook: usize) -> Result<i32, DetourError> {
    let aim = |to: usize| i32::try_from(to as i64 - (target + 5) as i64).ok();
    if let Some(jump) = aim(hook) {
        return Ok(jump);
    }
    let mut pages = CODE_PAGES.lock().unwrap_or_else(|e| e.into_inner());
    let serves = |&(page, used): &(usize, usize)| page.abs_diff(target) <= SHARE_RADIUS && used + DETOUR_ROOM <= CODE_PAGE_LEN;
    let index = match pages.iter().position(serves) {
        Some(index) => index,
        None => {
            let page = crate::tls::alloc_near_page(target, 0).map_err(|_| DetourError::NoRoom(target))?;
            pages.push((page as usize, 0));
            pages.len() - 1
        }
    };
    let (page, used) = pages[index];
    let relay = page + used;
    let jump = aim(relay).ok_or(DetourError::Reach(relay))?;
    let mut code = Vec::with_capacity(ABS_JMP_LEN);
    code.extend_from_slice(&ABS_JMP_OPCODE);
    code.extend_from_slice(&(hook as u64).to_le_bytes());
    unsafe {
        let mut old = 0u32;
        if VirtualProtect(page as *const _, CODE_PAGE_LEN, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(DetourError::Protect(page));
        }
        std::ptr::copy_nonoverlapping(code.as_ptr(), relay as *mut u8, code.len());
        VirtualProtect(page as *const _, CODE_PAGE_LEN, PAGE_EXECUTE_READ, &mut old);
        FlushInstructionCache(GetCurrentProcess(), relay as *const _, code.len());
    }
    pages[index].1 = used + DETOUR_ROOM;
    Ok(jump)
}

pub unsafe fn replace(target: usize, entry: &[u8], hook: usize) -> Result<(), DetourError> {
    unsafe { replace_behind(target, entry, 0, &[], hook) }
}

pub unsafe fn replace_behind(
    target: usize,
    entry: &[u8],
    kept: usize,
    before: &[u8],
    hook: usize,
) -> Result<(), DetourError> {
    let (len, at) = (entry.len(), kept + before.len());
    if len > MAX_DISPLACED || at + 5 > len {
        return Err(DetourError::Length(len));
    }
    if unsafe { std::slice::from_raw_parts(target as *const u8, len) } != entry {
        return Err(DetourError::OtherCode(target));
    }
    let jump = route_to_hook(target + at, hook)?;
    unsafe {
        let mut old = 0u32;
        if VirtualProtect(target as *const _, len, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(DetourError::Protect(target));
        }
        let bytes = std::slice::from_raw_parts_mut(target as *mut u8, len);
        bytes[kept..at].copy_from_slice(before);
        bytes[at] = 0xE9;
        bytes[at + 1..at + 5].copy_from_slice(&jump.to_le_bytes());
        bytes[at + 5..].fill(0xCC);
        VirtualProtect(target as *const _, len, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), target as *const _, len);
    }
    tracing::trace!(
        target = format_args!("{target:#x}"),
        hook = format_args!("{hook:#x}"),
        "replacement: placed"
    );
    Ok(())
}

pub unsafe fn call_site(target: usize, old: &[u8; 5], hook: usize) -> Result<(), DetourError> {
    unsafe { retarget(target, old, CALL_REL32, hook) }
}

pub unsafe fn jmp_site(target: usize, old: &[u8; 5], hook: usize) -> Result<(), DetourError> {
    unsafe { retarget(target, old, JMP_REL32, hook) }
}

const CALL_REL32: u8 = 0xE8;
const JMP_REL32: u8 = 0xE9;

unsafe fn retarget(target: usize, old: &[u8; 5], opcode: u8, hook: usize) -> Result<(), DetourError> {
    if old[0] != opcode {
        return Err(DetourError::OtherCode(target));
    }
    if unsafe { std::slice::from_raw_parts(target as *const u8, 5) } != old {
        return Err(DetourError::OtherCode(target));
    }
    let to = route_to_hook(target, hook)?;
    let mut new = [opcode; 5];
    new[1..].copy_from_slice(&to.to_le_bytes());
    unsafe { patch(target, old, &new) }
}

pub fn near_data(target: usize, len: usize) -> Result<usize, DetourError> {
    crate::tls::alloc_near_bytes(target, 0, len).map(|p| p as usize).map_err(|_| DetourError::NoRoom(target))
}

pub unsafe fn patch(target: usize, old: &[u8], new: &[u8]) -> Result<(), DetourError> {
    unsafe { patch_all(&[(target, old, new)]) }
}

pub unsafe fn patch_all(edits: &[(usize, &[u8], &[u8])]) -> Result<(), DetourError> {
    for &(target, old, new) in edits {
        if old.is_empty() || new.len() != old.len() {
            return Err(DetourError::Length(new.len()));
        }
        if unsafe { std::slice::from_raw_parts(target as *const u8, old.len()) } != old {
            return Err(DetourError::OtherCode(target));
        }
    }
    let mut pages: Vec<usize> = edits
        .iter()
        .flat_map(|&(target, old, _)| (target & !(CODE_PAGE_LEN - 1)..target + old.len()).step_by(CODE_PAGE_LEN))
        .collect();
    pages.sort_unstable();
    pages.dedup();
    let mut opened = Vec::with_capacity(pages.len());
    let mut refused = None;
    for page in pages {
        let mut before = 0u32;
        if unsafe { VirtualProtect(page as *const _, CODE_PAGE_LEN, PAGE_EXECUTE_READWRITE, &mut before) } == 0 {
            refused = Some(page);
            break;
        }
        opened.push((page, before));
    }
    if refused.is_none() {
        for &(target, _, new) in edits {
            unsafe {
                std::ptr::copy_nonoverlapping(new.as_ptr(), target as *mut u8, new.len());
                FlushInstructionCache(GetCurrentProcess(), target as *const _, new.len());
            }
        }
    }
    for (page, mut before) in opened {
        unsafe { VirtualProtect(page as *const _, CODE_PAGE_LEN, before, &mut before) };
    }
    refused.map_or(Ok(()), |page| Err(DetourError::Protect(page)))
}

pub unsafe fn call_stub(target: usize, old: &[u8], stub: &[u8]) -> Result<(), DetourError> {
    if !(5..=MAX_DISPLACED).contains(&old.len()) {
        return Err(DetourError::Length(old.len()));
    }
    if stub.len() > DETOUR_ROOM {
        return Err(DetourError::Length(stub.len()));
    }
    let at = {
        let mut pages = CODE_PAGES.lock().unwrap_or_else(|e| e.into_inner());
        let serves = |&(page, used): &(usize, usize)| page.abs_diff(target) <= SHARE_RADIUS && used + DETOUR_ROOM <= CODE_PAGE_LEN;
        let index = match pages.iter().position(serves) {
            Some(index) => index,
            None => {
                let page = crate::tls::alloc_near_page(target, 0).map_err(|_| DetourError::NoRoom(target))?;
                pages.push((page as usize, 0));
                pages.len() - 1
            }
        };
        let (page, used) = pages[index];
        unsafe {
            let mut was = 0u32;
            if VirtualProtect(page as *const _, CODE_PAGE_LEN, PAGE_EXECUTE_READWRITE, &mut was) == 0 {
                return Err(DetourError::Protect(page));
            }
            std::ptr::copy_nonoverlapping(stub.as_ptr(), (page + used) as *mut u8, stub.len());
            VirtualProtect(page as *const _, CODE_PAGE_LEN, PAGE_EXECUTE_READ, &mut was);
            FlushInstructionCache(GetCurrentProcess(), (page + used) as *const _, stub.len());
        }
        pages[index].1 = used + DETOUR_ROOM;
        page + used
    };
    let to = i32::try_from(at as i64 - (target + 5) as i64).map_err(|_| DetourError::Reach(at))?;
    let mut new = vec![0x90u8; old.len()];
    new[0] = 0xE8;
    new[1..5].copy_from_slice(&to.to_le_bytes());
    unsafe { patch(target, old, &new) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_READ, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, MapViewOfFile,
        PAGE_READONLY, PAGE_READWRITE, UnmapViewOfFile, VirtualAlloc, VirtualFree, VirtualQuery,
    };

    struct Pages(usize);

    impl Pages {
        fn new() -> Pages {
            let at = unsafe { VirtualAlloc(std::ptr::null(), 0x3000, MEM_RESERVE, PAGE_READWRITE) } as usize;
            assert_ne!(at, 0);
            let pages = Pages(at);
            for page in 0..2 {
                let start = at + page * 0x1000;
                unsafe {
                    assert_ne!(VirtualAlloc(start as *const _, 0x1000, MEM_COMMIT, PAGE_READWRITE) as usize, 0);
                    std::slice::from_raw_parts_mut(start as *mut u8, 0x1000).fill(page as u8 + 1);
                    let mut before = 0;
                    assert_ne!(VirtualProtect(start as *const _, 0x1000, PAGE_READONLY, &mut before), 0);
                }
            }
            pages
        }

        fn bytes(&self, at: usize, len: usize) -> &[u8] {
            unsafe { std::slice::from_raw_parts((self.0 + at) as *const u8, len) }
        }

        fn protection(&self, at: usize) -> u32 {
            let mut info = MEMORY_BASIC_INFORMATION::default();
            assert_ne!(unsafe { VirtualQuery((self.0 + at) as *const _, &mut info, size_of_val(&info)) }, 0);
            info.Protect
        }
    }

    impl Drop for Pages {
        fn drop(&mut self) {
            unsafe { VirtualFree(self.0 as *mut _, 0, MEM_RELEASE) };
        }
    }

    #[test]
    fn patches_go_in_together_and_leave_the_protection_as_it_was() {
        let pages = Pages::new();
        let at = |offset: usize| pages.0 + offset;
        let edits: [(usize, &[u8], &[u8]); 3] =
            [(at(8), &[1, 1], &[9, 8]), (at(0xfff), &[1, 2], &[7, 6]), (at(0x20), &[1], &[5])];
        unsafe { patch_all(&edits) }.unwrap();
        assert_eq!(pages.bytes(7, 4), [1, 9, 8, 1]);
        assert_eq!(pages.bytes(0xffe, 4), [1, 7, 6, 2]);
        assert_eq!(pages.bytes(0x20, 2), [5, 1]);
        assert_eq!((pages.protection(0), pages.protection(0x1000)), (PAGE_READONLY, PAGE_READONLY));
    }

    #[test]
    fn a_function_replaced_behind_its_first_bytes_keeps_them() {
        let pages = Pages::new();
        let (target, hook) = (pages.0 + 0x40, pages.0 + 0x800);
        unsafe { replace_behind(target, &[1; 12], 4, &[9, 8], hook) }.unwrap();
        let jump = (0x800_i32 - 0x4B).to_le_bytes();
        assert_eq!(pages.bytes(0x40, 13), [&[1, 1, 1, 1, 9, 8, 0xE9][..], &jump, &[0xCC, 1]].concat());
        assert_eq!(pages.protection(0), PAGE_READONLY);
        let short = unsafe { replace_behind(pages.0 + 0x60, &[1; 10], 4, &[9, 8], hook) };
        assert!(matches!(short, Err(DetourError::Length(10))));
        assert_eq!(pages.bytes(0x60, 10), [1; 10]);
    }

    #[test]
    fn one_patch_that_cannot_go_in_keeps_the_others_out() {
        let pages = Pages::new();
        let at = |offset: usize| pages.0 + offset;
        let other: [(usize, &[u8], &[u8]); 2] = [(at(8), &[1, 1], &[9, 8]), (at(0x10), &[1, 3], &[7, 6])];
        assert!(matches!(unsafe { patch_all(&other) }, Err(DetourError::OtherCode(target)) if target == at(0x10)));
        let short: [(usize, &[u8], &[u8]); 2] = [(at(8), &[1, 1], &[9, 8]), (at(0x10), &[1], &[7, 6])];
        assert!(matches!(unsafe { patch_all(&short) }, Err(DetourError::Length(2))));
        assert_eq!(pages.bytes(0, 0x1000), [1; 0x1000]);
        assert_eq!(pages.protection(0), PAGE_READONLY);
    }

    #[test]
    fn a_page_that_refuses_to_be_written_keeps_the_others_out() {
        let pages = Pages::new();
        unsafe {
            let mapping =
                CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READONLY, 0, 0x1000, std::ptr::null());
            assert!(!mapping.is_null());
            let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0x1000);
            let locked = view.Value as usize;
            assert_ne!(locked, 0);
            let edits: [(usize, &[u8], &[u8]); 2] = [(pages.0 + 8, &[1, 1], &[9, 8]), (locked + 4, &[0], &[7])];
            assert!(matches!(patch_all(&edits), Err(DetourError::Protect(page)) if page == locked));
            UnmapViewOfFile(view);
            CloseHandle(mapping);
        }
        assert_eq!(pages.bytes(0, 0x1000), [1; 0x1000]);
        assert_eq!(pages.protection(0), PAGE_READONLY);
    }
}
