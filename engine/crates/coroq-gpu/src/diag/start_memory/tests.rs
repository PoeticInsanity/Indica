// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::os::windows::io::AsRawHandle;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READONLY,
    PAGE_READWRITE, UnmapViewOfFile,
};

const LEN: usize = 2 << 20;

struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct View(MEMORY_MAPPED_VIEW_ADDRESS);

impl Drop for View {
    fn drop(&mut self) {
        unsafe { UnmapViewOfFile(self.0) };
    }
}

fn view(path: &std::path::Path, writes: bool) -> View {
    std::fs::write(path, vec![1u8; LEN]).unwrap();
    let file = std::fs::OpenOptions::new().read(true).write(writes).open(path).unwrap();
    let (section_of, view_of) = if writes { (PAGE_READWRITE, FILE_MAP_WRITE) } else { (PAGE_READONLY, FILE_MAP_READ) };
    unsafe {
        let section = CreateFileMappingW(file.as_raw_handle(), std::ptr::null(), section_of, 0, 0, std::ptr::null());
        let at = MapViewOfFile(section, view_of, 0, 0, LEN);
        CloseHandle(section);
        assert!(!at.Value.is_null());
        View(at)
    }
}

#[test]
fn the_files_of_the_drivers_cache_are_told_with_those_the_program_writes() {
    let root = Folder(std::env::temp_dir().join(format!("coroq-start-memory-{}", std::process::id())));
    let cache = root.0.join("DxcCache");
    std::fs::create_dir_all(&cache).unwrap();
    let own = format!("a{}.0.parc", std::process::id());
    let other = format!("a{}.1.parc", std::process::id());
    let beside = format!("b{}.bin", std::process::id());
    let views = [view(&cache.join(&own), true), view(&cache.join(&other), false), view(&root.0.join(&beside), true)];
    let files = visit_cache_views(None);
    assert!(files[&own].written && files[&own].bytes == LEN as u64);
    assert!(!files[&other].written && files[&other].bytes == LEN as u64);
    assert!(!files.contains_key(&beside));
    let said = driver_files().unwrap();
    assert!(said.contains(&format!("{own} 2 MB written")), "{said}");
    assert!(said.contains(&format!("{other} 2 MB")) && !said.contains(&format!("{other} 2 MB written")), "{said}");
    drop(views);
    assert!(!visit_cache_views(None).contains_key(&own));
}
