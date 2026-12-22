// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::sync::OnceLock;

pub(super) const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

pub(super) struct Record(Vec<u8>);

fn path(blake3_hex: &str) -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    coroq_base::names::cached_image(std::path::Path::new(&local), "series-x", &blake3_hex[..16])
}

pub(super) fn record(blake3_hex: &str) -> Option<Record> {
    std::fs::read(path(blake3_hex)?).ok().map(Record)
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

pub(super) fn assert_holds(rva: usize, bytes: &[u8]) {
    static IMAGE: OnceLock<Option<Record>> = OnceLock::new();
    if let Some(image) = IMAGE.get_or_init(|| record(BUILD)) {
        assert_eq!(image.at(rva, bytes.len()), Some(bytes), "title+{rva:#x}");
    }
}

pub(super) fn mapped_without_running() -> Option<usize> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{DONT_RESOLVE_DLL_REFERENCES, LoadLibraryExW};
    let wide: Vec<u16> = path(BUILD)?.as_os_str().encode_wide().chain([0]).collect();
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), DONT_RESOLVE_DLL_REFERENCES) };
    (!module.is_null()).then_some(module as usize)
}

pub(super) fn runnable(code: &[u8]) -> usize {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
    let page = unsafe { VirtualAlloc(std::ptr::null(), code.len(), MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
    assert!(!page.is_null());
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast::<u8>(), code.len()) };
    page as usize
}
