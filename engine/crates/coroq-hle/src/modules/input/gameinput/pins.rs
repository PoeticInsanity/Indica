// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::weather::Pin;

pub(super) unsafe fn code_at(at: usize, expected: &[u8]) -> bool {
    unsafe { std::slice::from_raw_parts(at as *const u8, expected.len()) == expected }
}

pub(super) unsafe fn held(base: usize, pins: &[Pin]) -> Result<(), String> {
    match pins.iter().find(|pin| !unsafe { code_at(base + pin.rva, pin.bytes) }) {
        None => Ok(()),
        Some(pin) => Err(format!(
            "the code at title+{:#x}, which names title+{:#x}, is not the code expected",
            pin.rva, pin.names
        )),
    }
}

pub(super) unsafe fn there<'a>(base: usize, code: impl IntoIterator<Item = (usize, &'a [u8])>) -> Result<(), String> {
    match code.into_iter().find(|(rva, bytes)| !unsafe { code_at(base + rva, bytes) }) {
        None => Ok(()),
        Some((rva, _)) => Err(format!("the code at title+{rva:#x} is not the code expected")),
    }
}

#[cfg(test)]
pub(super) mod file {
    use std::path::Path;
    use std::sync::LazyLock;

    pub const TITLE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

    pub struct File(Vec<u8>);

    pub fn here() -> Option<&'static File> {
        static HERE: LazyLock<Option<File>> = LazyLock::new(|| {
            let local = std::env::var_os("LOCALAPPDATA")?;
            let path = coroq_base::names::cached_image(Path::new(&local), "series-x", &TITLE[..16])?;
            std::fs::read(path).ok().map(File)
        });
        HERE.as_ref()
    }

    impl File {
        pub fn holds(&self, all: impl IntoIterator<Item = (usize, &'static [u8])>) {
            for (rva, bytes) in all {
                assert_eq!(self.at(rva, bytes.len()), Some(bytes), "title+{rva:#x}");
            }
        }

        fn at(&self, rva: usize, len: usize) -> Option<&[u8]> {
            let word = |o: usize| Some(u16::from_le_bytes(self.0.get(o..o + 2)?.try_into().ok()?));
            let long = |o: usize| Some(u32::from_le_bytes(self.0.get(o..o + 4)?.try_into().ok()?));
            let pe = long(0x3C)? as usize;
            let sections = usize::from(word(pe + 6)?);
            let optional = usize::from(word(pe + 20)?);
            (0..sections).find_map(|k| {
                let at = pe + 24 + optional + 40 * k;
                let [size, va, raw] = [8, 12, 20].map(|field| long(at + field));
                let (size, va, raw) = (size? as usize, va? as usize, raw? as usize);
                let from = raw + rva.checked_sub(va).filter(|&into| into < size)?;
                self.0.get(from..from + len)
            })
        }
    }
}

#[cfg(test)]
pub(super) mod page {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
    };

    pub struct Page(*mut std::ffi::c_void);

    impl Page {
        const SIZE: usize = 4096;

        pub fn new(parts: &[(usize, &[u8])]) -> Page {
            let page = unsafe {
                VirtualAlloc(std::ptr::null(), Page::SIZE, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE)
            };
            assert!(!page.is_null());
            let memory: &mut [u8] = unsafe { std::slice::from_raw_parts_mut(page.cast(), Page::SIZE) };
            for &(at, bytes) in parts {
                memory[at..at + bytes.len()].copy_from_slice(bytes);
            }
            Page(page)
        }

        pub fn base(&self) -> usize {
            self.0.addr()
        }
    }

    impl Drop for Page {
        fn drop(&mut self) {
            unsafe { VirtualFree(self.0, 0, MEM_RELEASE) };
        }
    }
}
