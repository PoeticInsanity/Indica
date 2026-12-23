// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::path::Path;

#[derive(Debug)]
pub(crate) struct Identity {
    pub(crate) version: [u16; 4],
    pub(crate) file_size: u64,
    pub(crate) sha256: &'static str,
    pub(crate) timestamp: u32,
    pub(crate) size_of_image: u32,
    pub(crate) text: (u32, u32),
}

#[derive(Debug)]
pub(crate) struct Site {
    pub(crate) role: &'static str,
    pub(crate) rva: u32,
    pub(crate) original: &'static [u8],
    pub(crate) patched: &'static [u8],
}

impl Site {
    pub(crate) fn span(&self) -> std::ops::Range<usize> {
        let differs = |i: &usize| self.original[*i] != self.patched[*i];
        let first = (0..self.original.len()).find(differs).unwrap_or(0);
        let last = (0..self.original.len()).rev().find(differs).map_or(first, |i| i + 1);
        first..last
    }
}

pub(crate) fn version_text(v: [u16; 4]) -> String {
    format!("{}.{}.{}.{}", v[0], v[1], v[2], v[3])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Page {
    pub(crate) owned: bool,
    pub(crate) image: bool,
    pub(crate) committed: bool,
    pub(crate) execute_read: bool,
    pub(crate) covers: bool,
}

impl Page {
    pub(crate) fn as_shipped(&self) -> bool {
        self.owned && self.image && self.committed && self.execute_read && self.covers
    }
}

pub(crate) trait Module {
    fn version(&self) -> Option<[u16; 4]>;
    fn file(&self) -> Result<(u64, String), String>;
    fn read(&self, rva: u32, len: usize) -> Option<Vec<u8>>;
    fn page(&self, rva: u32, len: usize) -> Option<Page>;
    fn write(&mut self, rva: u32, bytes: &[u8]) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Header {
    pub(crate) timestamp: u32,
    pub(crate) size_of_image: u32,
    pub(crate) text: Option<(u32, u32)>,
}

pub(crate) const HEADER_BYTES: usize = 0x1000;

pub(crate) fn header(bytes: &[u8]) -> Option<Header> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if bytes.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(0x3C)? as usize;
    let optional = pe + 24;
    let x64 = bytes.get(pe..pe + 4)? == b"PE\0\0"
        && u16_at(pe + 4)? == 0x8664
        && u16_at(optional)? == 0x20B;
    if !x64 {
        return None;
    }
    let sections = optional + usize::from(u16_at(pe + 20)?);
    let text = (0..usize::from(u16_at(pe + 6)?))
        .map(|i| sections + 40 * i)
        .find(|&at| bytes.get(at..at + 8) == Some(&b".text\0\0\0"[..]))
        .and_then(|at| {
            let (size, start) = (u32_at(at + 8)?, u32_at(at + 12)?);
            Some((start, start.checked_add(size)?))
        });
    Some(Header {
        timestamp: u32_at(pe + 8)?,
        size_of_image: u32_at(optional + 56)?,
        text,
    })
}

pub(crate) fn fixed_version(resource: &[u8]) -> Option<[u16; 4]> {
    const KEY: &str = "VS_VERSION_INFO";
    const FIXED: usize = 40;
    let u16_at = |at: usize| {
        Some(u16::from_le_bytes(
            resource.get(at..at + 2)?.try_into().ok()?,
        ))
    };
    let u32_at = |at: usize| {
        Some(u32::from_le_bytes(
            resource.get(at..at + 4)?.try_into().ok()?,
        ))
    };
    let key_matches = KEY
        .encode_utf16()
        .enumerate()
        .all(|(i, c)| u16_at(6 + 2 * i) == Some(c));
    if !key_matches || u16_at(2)? < 52 || u32_at(FIXED)? != 0xFEEF_04BD {
        return None;
    }
    let (high, low) = (u32_at(FIXED + 8)?, u32_at(FIXED + 12)?);
    Some([
        (high >> 16) as u16,
        high as u16,
        (low >> 16) as u16,
        low as u16,
    ])
}

pub(crate) struct Loaded {
    base: usize,
}

impl Loaded {
    pub(crate) fn new(module: usize) -> Self {
        Loaded { base: module }
    }

    pub(crate) fn repoint(&self, rva: u32, from: usize, to: usize) -> Result<(), String> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, PAGE_READWRITE, PAGE_WRITECOPY};
        let data = self.query(rva).is_some_and(|info| {
            info.AllocationBase as usize == self.base
                && info.State == MEM_COMMIT
                && matches!(info.Protect, PAGE_READWRITE | PAGE_WRITECOPY)
        });
        if !data || !(rva as usize).is_multiple_of(align_of::<AtomicUsize>()) {
            return Err(format!("no pointer can be written at {rva:#x}"));
        }
        let place = unsafe { AtomicUsize::from_ptr((self.base + rva as usize) as *mut usize) };
        match place.compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => Ok(()),
            Err(_) => Err(format!("the pointer at {rva:#x} is not the expected one")),
        }
    }

    fn query(
        &self,
        rva: u32,
    ) -> Option<windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION> {
        use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        let address = self.base.checked_add(rva as usize)?;
        let got = unsafe {
            VirtualQuery(
                address as *const c_void,
                &mut info,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        (got != 0).then_some(info)
    }
}

impl Module for Loaded {
    fn version(&self) -> Option<[u16; 4]> {
        use windows_sys::Win32::System::LibraryLoader::{
            FindResourceW, LoadResource, LockResource, SizeofResource,
        };
        const NAME: usize = 1;
        const KIND: usize = 16;
        let module = self.base as *mut c_void;
        let resource = unsafe {
            let found = FindResourceW(module, NAME as *const u16, KIND as *const u16);
            if found.is_null() {
                return None;
            }
            let size = SizeofResource(module, found) as usize;
            let data = LockResource(LoadResource(module, found)) as *const u8;
            if data.is_null() || size == 0 {
                return None;
            }
            std::slice::from_raw_parts(data, size)
        };
        fixed_version(resource)
    }

    fn file(&self) -> Result<(u64, String), String> {
        use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
        let mut path = vec![0u16; 32 * 1024];
        let len = unsafe {
            GetModuleFileNameW(
                self.base as *mut c_void,
                path.as_mut_ptr(),
                path.len() as u32,
            )
        } as usize;
        if len == 0 || len >= path.len() {
            return Err("the module's file name is not known".to_owned());
        }
        digest(Path::new(&String::from_utf16_lossy(&path[..len])))
    }

    fn read(&self, rva: u32, len: usize) -> Option<Vec<u8>> {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY,
            PAGE_GUARD, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
        };
        let readable = PAGE_READONLY
            | PAGE_READWRITE
            | PAGE_WRITECOPY
            | PAGE_EXECUTE_READ
            | PAGE_EXECUTE_READWRITE
            | PAGE_EXECUTE_WRITECOPY;
        let mut at = rva as usize;
        let end = rva as usize + len;
        while at < end {
            let info = self.query(at as u32)?;
            let usable = info.State == MEM_COMMIT
                && info.Protect & readable != 0
                && info.Protect & PAGE_GUARD == 0;
            if !usable {
                return None;
            }
            at = info.BaseAddress as usize + info.RegionSize - self.base;
        }
        let mut out = vec![0u8; len];
        unsafe {
            std::ptr::copy_nonoverlapping(
                (self.base + rva as usize) as *const u8,
                out.as_mut_ptr(),
                len,
            );
        }
        Some(out)
    }

    fn page(&self, rva: u32, len: usize) -> Option<Page> {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_IMAGE, PAGE_EXECUTE_READ};
        let info = self.query(rva)?;
        let end = self.base + rva as usize + len;
        Some(Page {
            owned: info.AllocationBase as usize == self.base,
            image: info.Type == MEM_IMAGE,
            committed: info.State == MEM_COMMIT,
            execute_read: info.Protect == PAGE_EXECUTE_READ,
            covers: end <= info.BaseAddress as usize + info.RegionSize,
        })
    }

    fn write(&mut self, rva: u32, bytes: &[u8]) -> Result<(), String> {
        use windows_sys::Win32::Foundation::GetLastError;
        use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
        use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let address = (self.base + rva as usize) as *mut c_void;
        let mut was = 0u32;
        if unsafe { VirtualProtect(address, bytes.len(), PAGE_EXECUTE_READWRITE, &mut was) } == 0 {
            return Err(format!(
                "the protection was not lifted (error {})",
                unsafe { GetLastError() }
            ));
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), address.cast::<u8>(), bytes.len());
        }
        let mut lifted = 0u32;
        let restored = unsafe { VirtualProtect(address, bytes.len(), was, &mut lifted) } != 0;
        unsafe { FlushInstructionCache(GetCurrentProcess(), address, bytes.len()) };
        if restored {
            Ok(())
        } else {
            Err(format!(
                "the protection was not given back (error {})",
                unsafe { GetLastError() }
            ))
        }
    }
}

pub(crate) fn digest(path: &Path) -> Result<(u64, String), String> {
    use std::io::Read as _;
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptHashData,
    };
    const REFUSED: &str = "the system's SHA-256 refused the file";
    let not_read = |e: std::io::Error| format!("{} not read ({e})", path.display());
    let mut file = std::fs::File::open(path).map_err(not_read)?;
    let mut hash = std::ptr::null_mut();
    let made = unsafe {
        BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut hash, std::ptr::null_mut(), 0, std::ptr::null(), 0, 0)
    };
    if made != 0 {
        return Err(REFUSED.to_owned());
    }
    let mut chunk = vec![0u8; 1 << 20];
    let mut len = 0u64;
    let read = loop {
        match file.read(&mut chunk) {
            Ok(0) => break Ok(()),
            Ok(n) if unsafe { BCryptHashData(hash, chunk.as_ptr(), n as u32, 0) } == 0 => len += n as u64,
            Ok(_) => break Err(REFUSED.to_owned()),
            Err(e) => break Err(not_read(e)),
        }
    };
    let mut out = [0u8; 32];
    let finished = unsafe {
        let status = BCryptFinishHash(hash, out.as_mut_ptr(), out.len() as u32, 0);
        BCryptDestroyHash(hash);
        status == 0
    };
    read?;
    if !finished {
        return Err(REFUSED.to_owned());
    }
    Ok((len, out.iter().map(|b| format!("{b:02x}")).collect()))
}

pub(crate) fn check_file(module: &impl Module, build: &Identity) -> Result<(), String> {
    let (size, digest) = module.file()?;
    if size != build.file_size || digest != build.sha256 {
        return Err(format!(
            "the file ({size} bytes, sha256 {}...) is not the pinned build's ({} bytes, \
             sha256 {}...)",
            digest.get(..12).unwrap_or(&digest),
            build.file_size,
            &build.sha256[..12]
        ));
    }
    Ok(())
}

pub(crate) fn check_image(module: &impl Module, build: &Identity) -> Result<(), String> {
    let header = module
        .read(0, HEADER_BYTES)
        .as_deref()
        .and_then(header)
        .ok_or("the mapped image has no readable x64 PE header")?;
    if header.timestamp != build.timestamp || header.size_of_image != build.size_of_image {
        return Err(format!(
            "the mapped image (timestamp {:#x}, size {:#x}) is not the pinned build's ({:#x}, {:#x})",
            header.timestamp, header.size_of_image, build.timestamp, build.size_of_image
        ));
    }
    if header.text != Some(build.text) {
        return Err(format!(
            "the mapped image's .text ({:x?}) is not the pinned build's ({:x?})",
            header.text, build.text
        ));
    }
    Ok(())
}

pub(crate) fn check_sites(module: &impl Module, sites: &[&Site]) -> Result<(), (&'static str, String)> {
    for site in sites {
        let len = site.original.len();
        let Some(now) = module.read(site.rva, len) else {
            return Err((
                "page_refused",
                format!("the {} site is not readable", site.role),
            ));
        };
        if now != site.original {
            return Err((
                "site_changed",
                format!(
                    "the {} site at {:#x} does not hold the shipped bytes (another tool may have \
                     changed it)",
                    site.role, site.rva
                ),
            ));
        }
        match module.page(site.rva, len) {
            Some(page) if page.as_shipped() => {}
            page => {
                return Err((
                    "page_refused",
                    format!("the {} site's page is not as shipped ({page:?})", site.role),
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn write_all(module: &mut impl Module, sites: &[&Site]) -> Result<(), (String, bool)> {
    for (done, site) in sites.iter().enumerate() {
        let span = site.span();
        let at = site.rva + span.start as u32;
        let failed = match module.write(at, &site.patched[span.clone()]) {
            Err(why) => Some(format!("the {} site was not written: {why}", site.role)),
            Ok(())
                if module.read(at, span.len()).as_deref() != Some(&site.patched[span.clone()]) =>
            {
                Some(format!(
                    "the {} site did not read back as written",
                    site.role
                ))
            }
            Ok(()) => match module.page(site.rva, site.original.len()) {
                Some(page) if page.as_shipped() => None,
                page => Some(format!(
                    "the {} site's page did not get its protection back ({page:?})",
                    site.role
                )),
            },
        };
        if let Some(why) = failed {
            return Err((why, put_back(module, &sites[..=done])));
        }
    }
    Ok(())
}

pub(crate) fn put_back(module: &mut impl Module, sites: &[&Site]) -> bool {
    let mut whole = true;
    for site in sites.iter().rev() {
        let span = site.span();
        let at = site.rva + span.start as u32;
        let original = &site.original[span.clone()];
        if module.read(at, span.len()).as_deref() == Some(original) {
            continue;
        }
        let back = module.write(at, original).is_ok()
            && module.read(at, span.len()).as_deref() == Some(original);
        whole &= back;
    }
    whole
}

#[cfg(test)]
pub(crate) mod stand_in {
    use super::*;

    pub(crate) struct Memory {
        pub(crate) at: u32,
        pub(crate) bytes: Vec<u8>,
        pub(crate) page: Page,
        pub(crate) refuses_after: usize,
    }

    impl Memory {
        pub(crate) fn holding(sites: &[&Site]) -> Self {
            let at = sites.iter().map(|s| s.rva).min().unwrap_or(0);
            let end = sites.iter().map(|s| s.rva + s.original.len() as u32).max().unwrap_or(0);
            let mut bytes = vec![0xCC; (end - at) as usize];
            for site in sites {
                let from = (site.rva - at) as usize;
                bytes[from..from + site.original.len()].copy_from_slice(site.original);
            }
            let page = Page { owned: true, image: true, committed: true, execute_read: true, covers: true };
            Self { at, bytes, page, refuses_after: usize::MAX }
        }

        fn range(&self, rva: u32, len: usize) -> Option<std::ops::Range<usize>> {
            let from = rva.checked_sub(self.at)? as usize;
            (from + len <= self.bytes.len()).then(|| from..from + len)
        }
    }

    impl Module for Memory {
        fn version(&self) -> Option<[u16; 4]> {
            None
        }

        fn file(&self) -> Result<(u64, String), String> {
            Err("no file".to_owned())
        }

        fn read(&self, rva: u32, len: usize) -> Option<Vec<u8>> {
            self.range(rva, len).map(|range| self.bytes[range].to_vec())
        }

        fn page(&self, rva: u32, len: usize) -> Option<Page> {
            self.range(rva, len).map(|_| self.page)
        }

        fn write(&mut self, rva: u32, bytes: &[u8]) -> Result<(), String> {
            if self.refuses_after == 0 {
                return Err("refused".to_owned());
            }
            self.refuses_after -= 1;
            let range = self.range(rva, bytes.len()).ok_or("outside")?;
            self.bytes[range].copy_from_slice(bytes);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stand_in::Memory;
    use super::*;

    const SITES: [Site; 2] = [
        Site { role: "first", rva: 0x100, original: &[1, 2, 3, 4], patched: &[1, 9, 3, 4] },
        Site { role: "second", rva: 0x110, original: &[5, 6], patched: &[5, 7] },
    ];

    fn sites() -> Vec<&'static Site> {
        const { &SITES }.iter().collect()
    }

    #[test]
    fn a_file_is_told_by_its_length_and_its_digest() {
        let exe = std::env::current_exe().unwrap();
        let bytes = std::fs::read(&exe).unwrap();
        let whole = (bytes.len() as u64, crate::platform::sha256(&bytes).unwrap());
        assert_eq!(digest(&exe).unwrap(), whole);
        assert!(digest(&exe.with_extension("missing")).is_err());
    }

    #[test]
    fn the_sites_are_written_and_put_back() {
        let mut memory = Memory::holding(&sites());
        let shipped = memory.bytes.clone();
        assert_eq!(check_sites(&memory, &sites()), Ok(()));
        assert_eq!(write_all(&mut memory, &sites()), Ok(()));
        assert_eq!((memory.bytes[1], memory.bytes[0x11]), (9, 7));
        assert_eq!(check_sites(&memory, &sites()).unwrap_err().0, "site_changed");
        assert!(put_back(&mut memory, &sites()));
        assert_eq!(memory.bytes, shipped);
    }

    #[test]
    fn a_write_that_fails_leaves_the_library_as_shipped() {
        let mut memory = Memory::holding(&sites());
        let shipped = memory.bytes.clone();
        memory.refuses_after = 1;
        let (why, undone) = write_all(&mut memory, &sites()).unwrap_err();
        assert!(why.contains("second") && !undone, "nothing can be written any more: {why}");
        memory.refuses_after = usize::MAX;
        assert!(put_back(&mut memory, &sites()));
        assert_eq!(memory.bytes, shipped);
    }

    #[test]
    fn a_page_another_tool_changed_is_left_alone() {
        let mut memory = Memory::holding(&sites());
        memory.page.execute_read = false;
        assert_eq!(check_sites(&memory, &sites()).unwrap_err().0, "page_refused");
    }

    #[test]
    fn a_pointer_of_the_data_is_changed_only_from_the_expected_one() {
        static POINTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(3);
        let base = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) } as usize;
        let loaded = Loaded::new(base);
        let rva = (POINTER.as_ptr() as usize - base) as u32;
        assert!(loaded.repoint(rva, 4, 5).is_err());
        assert_eq!(loaded.repoint(rva, 3, 5), Ok(()));
        assert_eq!(POINTER.load(std::sync::atomic::Ordering::Relaxed), 5);
        let (code, _) = loaded.read(0, HEADER_BYTES).as_deref().and_then(header).unwrap().text.unwrap();
        assert!(loaded.repoint(code, 0, 5).is_err() && loaded.repoint(rva + 4, 0, 5).is_err());
    }

    #[test]
    fn the_running_program_is_read_as_a_loaded_library() {
        let base = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) } as usize;
        let loaded = Loaded::new(base);
        let header = loaded.read(0, HEADER_BYTES).as_deref().and_then(header).unwrap();
        let (start, end) = header.text.unwrap();
        assert!(start < end && end <= header.size_of_image);
        assert!(loaded.page(start, 16).unwrap().as_shipped());
        assert_eq!(loaded.file().unwrap(), digest(&std::env::current_exe().unwrap()).unwrap());
    }
}
