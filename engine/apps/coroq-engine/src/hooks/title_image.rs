// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, Once, OnceLock, PoisonError};

pub(super) const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

pub(super) struct Record(Vec<u8>);

fn path(blake3_hex: &str) -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    coroq_base::names::cached_image(std::path::Path::new(&local), "series-x", &blake3_hex[..16])
}

fn or_said<T>(found: Option<T>) -> Option<T> {
    static SAID: Once = Once::new();
    if found.is_none() {
        SAID.call_once(|| {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "SKIPPED: the title's image is not on this machine, the tests that read it check nothing");
        });
    }
    found
}

pub(super) fn record(blake3_hex: &str) -> Option<Record> {
    or_said(path(blake3_hex).and_then(|at| std::fs::read(at).ok()).map(Record))
}

impl Record {
    pub(super) fn at(&self, rva: usize, len: usize) -> Option<&[u8]> {
        let image = &self.0;
        let u16_at = |o: usize| image.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let u32_at = |o: usize| image.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let pe = u32_at(0x3C)? as usize;
        let sections = usize::from(u16_at(pe + 6)?);
        let optional = usize::from(u16_at(pe + 20)?);
        (0..sections).find_map(|k| {
            let at = pe + 24 + optional + 40 * k;
            let (size, va, raw) = (u32_at(at + 8)? as usize, u32_at(at + 12)? as usize, u32_at(at + 20)? as usize);
            if !(va..va + size).contains(&rva) {
                return None;
            }
            image.get(raw + rva - va..raw + rva - va + len)
        })
    }
}

fn kept() -> Option<&'static Record> {
    static IMAGE: OnceLock<Option<Record>> = OnceLock::new();
    IMAGE.get_or_init(|| record(BUILD)).as_ref()
}

pub(super) fn assert_holds(rva: usize, bytes: &[u8]) {
    if let Some(image) = kept() {
        assert_eq!(image.at(rva, bytes.len()), Some(bytes), "title+{rva:#x}");
    }
}

pub(super) fn assert_aims(places: &[(usize, usize, usize)]) {
    let Some(image) = kept() else { return };
    for &(address, field, after) in places {
        let distance = image.at(field, 4).unwrap_or_else(|| panic!("no code at title+{field:#x}"));
        assert_eq!(aims_at(field, distance, 0, after), address, "title+{field:#x} aims elsewhere than at title+{address:#x}");
    }
}

pub(super) fn aims_at(rva: usize, bytes: &[u8], field: usize, after: usize) -> usize {
    let distance = i32::from_le_bytes(bytes[field..field + 4].try_into().expect("four bytes"));
    (rva + field + 4 + after).wrapping_add_signed(distance as isize)
}

pub(super) fn mapped_without_running() -> Option<(usize, MutexGuard<'static, ()>)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{DONT_RESOLVE_DLL_REFERENCES, LoadLibraryExW};
    static ONE_TEST_AT_A_TIME: Mutex<()> = Mutex::new(());
    let at = or_said(path(BUILD).filter(|at| at.is_file()))?;
    let wide: Vec<u16> = at.as_os_str().encode_wide().chain([0]).collect();
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), DONT_RESOLVE_DLL_REFERENCES) };
    let turn = ONE_TEST_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    (!module.is_null()).then_some((module as usize, turn))
}

pub(super) fn runnable(code: &[u8]) -> usize {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
    let page = unsafe { VirtualAlloc(std::ptr::null(), code.len(), MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
    assert!(!page.is_null());
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast::<u8>(), code.len()) };
    page as usize
}

pub(super) fn with_pages(end: usize, pages: &[std::ops::Range<usize>]) -> usize {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, VirtualAlloc};
    let base = with_room_around(end, MEM_RESERVE, PAGE_NOACCESS) as usize;
    for page in pages {
        let got = unsafe { VirtualAlloc((base + page.start) as *const _, page.len(), MEM_COMMIT, PAGE_EXECUTE_READWRITE) };
        assert!(!got.is_null());
    }
    base
}

pub(super) fn with_code(code: &[(usize, usize)], data: &[usize]) -> Option<usize> {
    let image = kept()?;
    let page = |rva: usize| rva & !0xFFF..(rva & !0xFFF) + 0x1000;
    let of_code = code.iter().flat_map(|&(rva, len)| [page(rva), page(rva + len - 1)]);
    let pages: Vec<_> = of_code.chain(data.iter().copied().map(page)).collect();
    let base = with_pages(pages.iter().map(|page| page.end).max()?, &pages);
    for &(rva, len) in code {
        write(base + rva, image.at(rva, len)?);
    }
    Some(base)
}

pub(super) fn jump(at: usize, to: usize) {
    let mut code = [0x48, 0xB8, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xE0];
    code[2..10].copy_from_slice(&to.to_le_bytes());
    write(at, &code);
}

pub(super) struct Roomy {
    start: *mut u8,
    len: usize,
}

pub(super) fn roomy(len: usize) -> Roomy {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE};
    Roomy { start: with_room_around(len, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE), len }
}

fn with_room_around(len: usize, how: u32, protection: u32) -> *mut u8 {
    use windows_sys::Win32::System::Memory::{MEM_RELEASE, MEM_RESERVE, PAGE_NOACCESS, VirtualAlloc, VirtualFree};
    const ROOM: usize = 0x2000_0000;
    for _ in 0..64 {
        let hole = unsafe { VirtualAlloc(std::ptr::null(), len + 2 * ROOM, MEM_RESERVE, PAGE_NOACCESS) };
        assert!(!hole.is_null());
        assert_ne!(unsafe { VirtualFree(hole, 0, MEM_RELEASE) }, 0);
        let start = unsafe { VirtualAlloc(hole.wrapping_byte_add(ROOM), len, how, protection) };
        if !start.is_null() {
            return start.cast();
        }
    }
    panic!("no hole of {len:#x} bytes with room around it");
}

impl std::ops::Deref for Roomy {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.start, self.len) }
    }
}

impl std::ops::DerefMut for Roomy {
    fn deref_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.start, self.len) }
    }
}

impl Drop for Roomy {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Memory::{MEM_RELEASE, VirtualFree};
        unsafe { VirtualFree(self.start.cast(), 0, MEM_RELEASE) };
    }
}

pub(super) fn write(at: usize, bytes: &[u8]) {
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) };
}
