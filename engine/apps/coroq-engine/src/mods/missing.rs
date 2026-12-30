// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::Path;

use anyhow::Result;
use object::LittleEndian;
use object::read::pe::PeFile64;
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW,
};

const MOST: usize = 512;

fn plain(name: &str) -> bool {
    name.len() <= 128
        && name.bytes().all(|byte| byte.is_ascii_graphic() || byte == b' ')
        && !name.contains(['/', '\\', ':', ';', ',', '"'])
}

fn windows_itself(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("api-ms-") || name.starts_with("ext-ms-")
}

fn needs(path: &Path) -> Result<Vec<String>> {
    let bytes = std::fs::read(path)?;
    let file = PeFile64::parse(bytes.as_slice())?;
    let mut names = Vec::new();
    let Some(table) = file.import_table()? else {
        return Ok(names);
    };
    let mut libraries = table.descriptors()?;
    while names.len() < MOST
        && let Some(library) = libraries.next()?
    {
        names.push(String::from_utf8_lossy(table.name(library.name.get(LittleEndian))?).into_owned());
    }
    Ok(names)
}

fn found(name: &str) -> bool {
    if super::in_memory(OsStr::new(name)).is_some() {
        return true;
    }
    let flags = LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE;
    let read = |wide| unsafe { LoadLibraryExW(wide, std::ptr::null_mut(), flags) };
    match super::load_library(Path::new(name), read) {
        Ok(file) => {
            unsafe { FreeLibrary(file) };
            true
        }
        Err(_) => false,
    }
}

pub(super) fn libraries(path: &Path, own_folder: bool) -> Vec<String> {
    let mut missing = Vec::new();
    let mut seen = HashSet::new();
    let mut files = vec![path.to_owned()];
    while let Some(file) = files.pop() {
        for name in needs(&file).unwrap_or_default() {
            if !plain(&name) || windows_itself(&name) || seen.len() >= MOST || !seen.insert(name.to_lowercase()) {
                continue;
            }
            let beside = path.with_file_name(&name);
            if own_folder && beside.is_file() {
                files.push(beside);
            } else if !found(&name) {
                missing.push(name);
            }
        }
    }
    missing
}
