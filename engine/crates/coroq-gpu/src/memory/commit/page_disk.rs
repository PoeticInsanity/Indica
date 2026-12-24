// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows_sys::Win32::System::ProcessStatus::{ENUM_PAGE_FILE_INFORMATION, K32EnumPageFilesW};
use windows_sys::core::PCWSTR;

type Control =
    unsafe extern "system" fn(HANDLE, u32, *const c_void, u32, *mut c_void, u32, *mut u32, *mut c_void) -> i32;

const QUERY_PROPERTY: u32 = 0x002D_1400;
const SEEK_PENALTY: u32 = 7;

fn page_files() -> Vec<String> {
    unsafe extern "system" fn add(names: *mut c_void, _: *mut ENUM_PAGE_FILE_INFORMATION, name: PCWSTR) -> i32 {
        if !name.is_null() {
            let len = (0..).take_while(|&at| unsafe { *name.add(at) } != 0).count();
            let name = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, len) });
            unsafe { (*names.cast::<Vec<String>>()).push(name) };
        }
        1
    }
    let mut names = Vec::<String>::new();
    unsafe { K32EnumPageFilesW(Some(add), (&raw mut names).cast()) };
    names
}

fn volume_of(file: &str) -> Option<String> {
    let letter = file[..file.find(':')?].chars().next_back().filter(char::is_ascii_alphabetic)?;
    Some(format!(r"\\.\{letter}:"))
}

fn has_to_seek(volume: &str) -> Option<bool> {
    let control = unsafe { crate::platform::proc_address("kernel32.dll", c"DeviceIoControl") }?;
    let control = unsafe { std::mem::transmute::<*const c_void, Control>(control) };
    let name: Vec<u16> = volume.encode_utf16().chain([0]).collect();
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    let disk = unsafe { CreateFileW(name.as_ptr(), 0, share, null(), OPEN_EXISTING, 0, null_mut()) };
    if disk == INVALID_HANDLE_VALUE {
        return None;
    }
    let (asked, mut answer, mut read) = ([SEEK_PENALTY, 0, 0], [0u32; 3], 0);
    let (question, told, len) = (asked.as_ptr().cast(), answer.as_mut_ptr().cast(), size_of_val(&asked) as u32);
    let done = unsafe { control(disk, QUERY_PROPERTY, question, len, told, len, &mut read, null_mut()) } != 0;
    unsafe { CloseHandle(disk) };
    (done && read > 8).then_some(answer[2] & 0xFF != 0)
}

pub(super) fn on_a_hard_disk() -> Option<String> {
    page_files().into_iter().find(|file| volume_of(file).and_then(|volume| has_to_seek(&volume)) == Some(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_of_a_page_file_is_its_letter_s() {
        assert_eq!(volume_of(r"C:\pagefile.sys").as_deref(), Some(r"\\.\C:"));
        assert_eq!(volume_of(r"\??\d:\pagefile.sys").as_deref(), Some(r"\\.\d:"));
        for unknown in [r"\Device\HarddiskVolume3\pagefile.sys", "pagefile.sys", ":", ""] {
            assert_eq!(volume_of(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn windows_tells_the_page_files_and_whether_their_disks_have_to_seek() {
        let files = page_files();
        let told: Vec<_> = files.iter().map(|file| volume_of(file).and_then(|volume| has_to_seek(&volume))).collect();
        println!("{files:?} {told:?}");
        let slow = told.iter().position(|&seeks| seeks == Some(true));
        assert_eq!(on_a_hard_disk(), slow.map(|at| files[at].clone()));
        assert_eq!(has_to_seek(r"\\.\no volume has this name"), None);
    }
}
