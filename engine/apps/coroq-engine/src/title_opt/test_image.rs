// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ptr::null;

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE,
    VirtualAlloc, VirtualFree, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const PAGE: usize = 0x1000;

pub(super) struct TitleImage {
    base: usize,
    len: usize,
    info: coroq_image::Image,
}

impl TitleImage {
    fn reserve(len: usize, sections: Vec<coroq_image::Section>) -> TitleImage {
        let len = len.next_multiple_of(PAGE);
        let base = unsafe { VirtualAlloc(null(), len + PAGE, MEM_RESERVE, PAGE_NOACCESS) } as usize;
        assert_ne!(base, 0);
        let info = coroq_image::Image {
            image_base: 0,
            entry_rva: 0,
            size_of_image: len as u32,
            stack_commit: 0,
            stack_reserve: 0,
            machine: 0,
            timestamp: 0,
            characteristics: 0,
            dll_characteristics: 0,
            subsystem: 0,
            sections,
            tls: None,
            imports: Vec::new(),
            exports: Vec::new(),
            delay_imports: Vec::new(),
            codeview: None,
            has_exception_table: false,
            has_relocations: false,
            has_load_config: false,
        };
        TitleImage { base, len, info }
    }

    fn commit(&self, start: usize, end: usize, protection: u32) {
        let first = start & !(PAGE - 1);
        let len = end.next_multiple_of(PAGE) - first;
        assert!(end <= self.len);
        assert!(!unsafe { VirtualAlloc((self.base + first) as *const _, len, MEM_COMMIT, protection) }.is_null());
    }

    pub(super) fn plain(len: usize) -> TitleImage {
        let image = Self::reserve(len, Vec::new());
        image.commit(0, len, PAGE_READWRITE);
        image
    }

    pub(super) fn with_code(parts: &[(usize, &[u8])]) -> TitleImage {
        let sections = parts
            .iter()
            .map(|(rva, code)| coroq_image::Section {
                name: ".text".to_owned(),
                characteristics: 0x6000_0020,
                rva: *rva as u32,
                file_offset: 0,
                virtual_size: code.len() as u32,
                file_size: code.len() as u32,
            })
            .collect();
        let end = parts.iter().map(|(rva, code)| rva + code.len()).max().unwrap();
        let image = Self::reserve(end, sections);
        for (rva, code) in parts {
            image.commit(*rva, rva + code.len(), PAGE_EXECUTE_READWRITE);
            image.write(*rva, code);
        }
        image
    }

    fn write(&self, rva: usize, bytes: &[u8]) {
        assert!(rva + bytes.len() <= self.len);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), (self.base + rva) as *mut u8, bytes.len());
            FlushInstructionCache(GetCurrentProcess(), (self.base + rva) as *const _, bytes.len());
        }
    }

    pub(super) fn base(&self) -> usize {
        self.base
    }

    pub(super) fn info(&self) -> &coroq_image::Image {
        &self.info
    }

    pub(super) fn code(&self, rva: usize, len: usize) -> Vec<u8> {
        assert!(rva + len <= self.len);
        unsafe { std::slice::from_raw_parts((self.base + rva) as *const u8, len) }.to_vec()
    }

    pub(super) fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.base as *const u8, self.len) }
    }

    pub(super) fn fill(&self, value: u8) {
        unsafe { std::ptr::write_bytes(self.base as *mut u8, value, self.len) };
    }

    pub(super) fn make_read_only(&self) {
        let mut before = 0;
        assert_ne!(unsafe { VirtualProtect(self.base as *const _, self.len, PAGE_READONLY, &mut before) }, 0);
    }
}

impl Drop for TitleImage {
    fn drop(&mut self) {
        unsafe { VirtualFree(self.base as *mut _, 0, MEM_RELEASE) };
    }
}
