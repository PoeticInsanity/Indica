// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::{self, Write as _};
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_CREATE, FILE_NON_DIRECTORY_FILE, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, OBJ_CASE_INSENSITIVE, UNICODE_STRING};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_READ};

use super::write_all;
use crate::report::Utc;

const PATH_UNITS: usize = 1024;
const MOST_A_SECOND: u32 = 9;

static FOLDER: OnceLock<Vec<u16>> = OnceLock::new();

pub(in crate::crash) fn prepare(folder: &Path) {
    FOLDER.get_or_init(|| of_the_system(folder));
}

pub(super) fn prepared() -> bool {
    FOLDER.get().is_some()
}

fn of_the_system(folder: &Path) -> Vec<u16> {
    let whole = std::path::absolute(folder).unwrap_or_else(|_| folder.to_owned());
    let path: Vec<u16> = whole.as_os_str().encode_wide().collect();
    let is = |start: &str| path.starts_with(&start.encode_utf16().collect::<Vec<u16>>());
    let (root, from) = match () {
        () if is(r"\\?\") => (r"\??\", 4),
        () if is(r"\\") => (r"\??\UNC\", 2),
        () => (r"\??\", 0),
    };
    let mut path: Vec<u16> = root.encode_utf16().chain(path[from..].iter().copied()).collect();
    while path.last() == Some(&u16::from(b'\\')) {
        path.pop();
    }
    path
}

pub(super) struct File(HANDLE);

impl fmt::Write for File {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        write_all(self.0, s.as_bytes());
        Ok(())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

struct Name<'a> {
    room: &'a mut [u16],
    len: usize,
}

impl fmt::Write for Name<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for unit in s.encode_utf16() {
            *self.room.get_mut(self.len).ok_or(fmt::Error)? = unit;
            self.len += 1;
        }
        Ok(())
    }
}

pub(super) fn create(now: &Utc) -> Option<File> {
    (1..=MOST_A_SECOND).find_map(|n| {
        named(|name| {
            name.write_str("crash-")?;
            now.write_stem(name)?;
            if n > 1 {
                write!(name, "-{n}")?;
            }
            name.write_str(".txt")
        })
    })
}

pub(super) fn leave(name: &str) {
    drop(named(|path| path.write_str(name)));
}

fn named(write: impl FnOnce(&mut Name) -> fmt::Result) -> Option<File> {
    let folder = FOLDER.get()?;
    let mut path = [0u16; PATH_UNITS];
    path.get_mut(..folder.len())?.copy_from_slice(folder);
    let mut name = Name { room: &mut path[folder.len()..], len: 0 };
    name.write_str(r"\").ok()?;
    write(&mut name).ok()?;
    let units = folder.len() + name.len;
    new_file(&mut path[..units])
}

fn new_file(path: &mut [u16]) -> Option<File> {
    let bytes = u16::try_from(size_of_val(path)).ok()?;
    let name = UNICODE_STRING { Length: bytes, MaximumLength: bytes, Buffer: path.as_mut_ptr() };
    let attributes = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: null_mut(),
        ObjectName: &name,
        Attributes: OBJ_CASE_INSENSITIVE,
        SecurityDescriptor: null(),
        SecurityQualityOfService: null(),
    };
    let (mut file, mut status) = (null_mut(), unsafe { std::mem::zeroed() });
    let made = unsafe {
        NtCreateFile(
            &mut file,
            FILE_GENERIC_WRITE,
            &attributes,
            &mut status,
            null(),
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ,
            FILE_CREATE,
            FILE_SYNCHRONOUS_IO_NONALERT | FILE_NON_DIRECTORY_FILE,
            null(),
            0,
        )
    };
    (made >= 0).then_some(File(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_named_as_the_system_names_it() {
        let named = |folder: &str| String::from_utf16(&of_the_system(Path::new(folder))).unwrap();
        assert_eq!(named(r"C:\a\logs"), r"\??\C:\a\logs");
        assert_eq!(named(r"C:\a/logs\"), r"\??\C:\a\logs");
        assert_eq!(named(r"\\?\C:\a"), r"\??\C:\a");
        assert_eq!(named(r"\\server\share\logs"), r"\??\UNC\server\share\logs");
    }
}
