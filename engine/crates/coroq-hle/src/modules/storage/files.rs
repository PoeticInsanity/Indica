// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]
#![allow(clippy::too_many_arguments)]

use std::ffi::{CStr, c_char, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use windows_sys::Win32::Globalization::{CP_ACP, MultiByteToWideChar};
use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;

use super::waits;
use crate::{HleExport, HleModule, hle_export};

macro_rules! host {
    ($dll:literal, $name:literal: $ty:ty) => {{
        static RESOLVED: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let address = *RESOLVED.get_or_init(|| {
            crate::host::function($dll, $name)
                .unwrap_or_else(|| panic!("the host lacks {}!{}", $dll, $name))
        });
        unsafe { std::mem::transmute::<usize, $ty>(address) }
    }};
}
pub(crate) use host;

static MOUNTS: Mutex<Vec<(u16, Vec<u16>)>> = Mutex::new(Vec::new());

fn drives() -> MutexGuard<'static, Vec<(u16, Vec<u16>)>> {
    MOUNTS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn assign_letter(root: &Path) -> Option<char> {
    let wide = encode_root(root);
    let mut drives = drives();
    if let Some(&(letter, _)) = drives.iter().find(|(_, r)| *r == wide) {
        return char::from_u32(letter.into());
    }
    let host = unsafe { GetLogicalDrives() };
    let letter = (b'D'..=b'Z').rev().find(|&l| {
        host >> (l - b'A') & 1 == 0 && !drives.iter().any(|(m, _)| *m == u16::from(l))
    })?;
    tracing::debug!(drive = %char::from(letter), root = %root.display(), "virtual drive: mounted");
    drives.push((letter.into(), wide));
    Some(letter.into())
}

pub fn mount_at(letter: char, root: &Path) {
    let letter = letter.to_ascii_uppercase();
    let Some(index) = u32::from(letter)
        .checked_sub(u32::from('A'))
        .filter(|i| *i < 26)
    else {
        return;
    };
    let hides_host_drive = unsafe { GetLogicalDrives() } >> index & 1 != 0;
    tracing::debug!(drive = %letter, root = %root.display(), hides_host_drive, "virtual drive: mounted");
    let mut drives = drives();
    drives.retain(|(l, _)| u32::from(*l) != u32::from(letter));
    drives.push((letter as u16, encode_root(root)));
}

fn encode_root(root: &Path) -> Vec<u16> {
    let root = std::path::absolute(root).unwrap_or_else(|_| root.to_owned());
    let mut wide: Vec<u16> = root.as_os_str().encode_wide().collect();
    let minimum = if wide.starts_with(&LONG_PREFIX) { LONG_PREFIX.len() + 3 } else { 3 };
    while wide.len() > minimum && wide.last().is_some_and(|c| SLASHES.contains(c)) {
        wide.pop();
    }
    wide
}

const SLASHES: [u16; 2] = [b'\\' as u16, b'/' as u16];
const LONG_PREFIX: [u16; 4] = [b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16];

const LONG_FORM_AT: usize = 248;

const PATH_CAP: usize = 32_768;

fn push_tail(out: &mut Vec<u16>, tail: &[u16]) {
    let backslash = u16::from(b'\\');
    let dot = u16::from(b'.');
    let root = out.len();
    for part in tail.split(|c| SLASHES.contains(c)) {
        match part {
            [] => {}
            [d] if *d == dot => {}
            [d, e] if [*d, *e] == [dot; 2] => {
                let keep = out[root..].iter().rposition(|&c| c == backslash).unwrap_or(0);
                out.truncate(root + keep);
            }
            _ => {
                if out.last() != Some(&backslash) {
                    out.push(backslash);
                }
                out.extend_from_slice(part);
            }
        }
    }
    if (tail.is_empty() || tail.last().is_some_and(|c| SLASHES.contains(c))) && out.last() != Some(&backslash) {
        out.push(backslash);
    }
}

pub(crate) fn translate(path: &[u16]) -> Option<Vec<u16>> {
    let (prefix, rest) = match path.strip_prefix(&LONG_PREFIX[..]) {
        Some(rest) => (&LONG_PREFIX[..], rest),
        None => (&[][..], path),
    };
    let &[letter, colon, ..] = rest else {
        return None;
    };
    if colon != u16::from(b':') {
        return None;
    }
    let letter = u8::try_from(letter).ok().filter(u8::is_ascii_alphabetic)?;
    let letter = u16::from(letter.to_ascii_uppercase());
    let drives = drives();
    let (_, root) = drives.iter().find(|(l, _)| *l == letter)?;
    Some(mounted_path(prefix, root, &rest[2..]))
}

fn mounted_path(prefix: &[u16], root: &[u16], tail: &[u16]) -> Vec<u16> {
    let join = !root.last().is_some_and(|c| SLASHES.contains(c)) && !tail.first().is_some_and(|c| SLASHES.contains(c));
    let long = !prefix.is_empty() || root.len() + usize::from(join) + tail.len() >= LONG_FORM_AT;
    let mut out = Vec::with_capacity(root.len() + tail.len() + 10);
    if !long || root.starts_with(&LONG_PREFIX) {
        out.extend_from_slice(root);
    } else {
        out.extend_from_slice(&LONG_PREFIX);
        if let Some(unc) = root.strip_prefix(&[u16::from(b'\\'); 2][..]) {
            out.extend("UNC\\".encode_utf16());
            out.extend_from_slice(unc);
        } else {
            out.extend_from_slice(root);
        }
    }
    push_tail(&mut out, tail);
    out.push(0);
    out
}

struct Wide(*const u16, Option<Vec<u16>>, #[allow(dead_code)] waits::Asked);

impl Wide {
    fn ptr(&self) -> *const u16 {
        self.1.as_ref().map_or(self.0, |p| p.as_ptr())
    }
}

fn wide(path: *const u16) -> Wide {
    if path.is_null() {
        return Wide(path, None, waits::Asked::nothing());
    }
    let path_slice = unsafe {
        let len = (0..PATH_CAP).take_while(|&i| *path.add(i) != 0).count();
        if len == PATH_CAP {
            return Wide(path, None, waits::Asked::nothing());
        }
        std::slice::from_raw_parts(path, len)
    };
    let host = translate(path_slice);
    trace(path_slice, host.as_deref());
    Wide(path, host, waits::Asked::file(path_slice))
}

fn trace(path: &[u16], host: Option<&[u16]>) {
    tracing::trace!(
        path = %String::from_utf16_lossy(path),
        host = host.map(|h| String::from_utf16_lossy(&h[..h.len() - 1])),
        "title path: passed to the host"
    );
}

fn narrow(path: *const c_char) -> Option<Vec<u16>> {
    if path.is_null() {
        return None;
    }
    let bytes = unsafe {
        let len = (0..PATH_CAP).take_while(|&i| *path.add(i) != 0).count();
        if len == PATH_CAP {
            return None;
        }
        std::slice::from_raw_parts(path.cast::<u8>(), len)
    };
    match bytes.strip_prefix(br"\\?\").unwrap_or(bytes) {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => {}
        _ => {
            tracing::trace!(path = %String::from_utf8_lossy(bytes), "title path: passed to the host");
            return None;
        }
    }
    let len = i32::try_from(bytes.len()).ok()?;
    let wide = unsafe {
        let n = MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, std::ptr::null_mut(), 0);
        let mut wide = vec![0u16; usize::try_from(n).ok()?];
        MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), n);
        wide
    };
    let host = translate(&wide);
    trace(&wide, host.as_deref());
    host
}

fn widen(mode: *const c_char) -> Vec<u16> {
    if mode.is_null() {
        return vec![0];
    }
    let bytes = unsafe { CStr::from_ptr(mode) }.to_bytes();
    bytes.iter().map(|&b| u16::from(b)).chain([0]).collect()
}

type Handle = *mut c_void;
type File = *mut c_void;

mod title_io {
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{GENERIC_ALL, GENERIC_WRITE};
    use windows_sys::Win32::Storage::FileSystem::{
        CREATEFILE2_EXTENDED_PARAMETERS, FILE_APPEND_DATA, FILE_FLAG_NO_BUFFERING,
        FILE_FLAG_OVERLAPPED, FILE_FLAG_RANDOM_ACCESS, FILE_WRITE_DATA,
    };

    const WRITES: u32 = GENERIC_WRITE | GENERIC_ALL | FILE_WRITE_DATA | FILE_APPEND_DATA;

    pub(super) fn buffered() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| {
            let on = std::env::var_os("COROQ_FILE_BUFFERED").is_none_or(|v| v != "0");
            tracing::info!(on, "title files: Windows read cache (COROQ_FILE_BUFFERED)");
            on
        })
    }

    pub(super) fn flags(access: u32, flags: u32, on: bool) -> u32 {
        if on && access & WRITES == 0 && flags & FILE_FLAG_OVERLAPPED == 0 {
            let sent = flags & !(FILE_FLAG_NO_BUFFERING | FILE_FLAG_RANDOM_ACCESS);
            if sent != flags {
                tracing::trace!(access, flags, sent, "title file: enabling buffered reads");
            }
            sent
        } else {
            flags
        }
    }

    pub(super) unsafe fn extended(
        access: u32,
        params: *const CREATEFILE2_EXTENDED_PARAMETERS,
        on: bool,
    ) -> Option<CREATEFILE2_EXTENDED_PARAMETERS> {
        if !on || params.is_null() {
            return None;
        }
        let size = unsafe { params.cast::<u32>().read_unaligned() };
        if size as usize != size_of::<CREATEFILE2_EXTENDED_PARAMETERS>() {
            return None;
        }
        let mut copy = unsafe { params.read_unaligned() };
        let sent = flags(access, copy.dwFileFlags, on);
        if sent == copy.dwFileFlags {
            return None;
        }
        copy.dwFileFlags = sent;
        Some(copy)
    }

    #[cfg(feature = "diagnostics")]
    pub(super) fn read(len: u32, ns: u64) {
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        use std::time::Instant;
        static READS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
        static LAST: AtomicU64 = AtomicU64::new(0);
        static START: OnceLock<Instant> = OnceLock::new();
        READS[0].fetch_add(1, Relaxed);
        READS[1].fetch_add(u64::from(len), Relaxed);
        READS[2].fetch_add(ns, Relaxed);
        if len <= 4096 {
            READS[3].fetch_add(1, Relaxed);
        }
        let now = START.get_or_init(Instant::now).elapsed().as_millis() as u64;
        let last = LAST.load(Relaxed);
        if now.saturating_sub(last) < 2000 || LAST.compare_exchange(last, now, Relaxed, Relaxed).is_err() {
            return;
        }
        let [calls, bytes, ns, small] = READS.each_ref().map(|n| n.swap(0, Relaxed));
        if calls >= 1000 {
            tracing::info!(
                elapsed_ms = now - last, calls, bytes, small, average_us = ns / calls / 1000,
                "title ReadFile burst (small reads up to 4 KiB)"
            );
        }
    }

    #[test]
    fn only_synchronous_readers_use_the_file_cache() {
        use windows_sys::Win32::Foundation::GENERIC_READ;
        let original = FILE_FLAG_NO_BUFFERING | FILE_FLAG_RANDOM_ACCESS | 0x80;
        assert_eq!(flags(GENERIC_READ, original, true), 0x80);
        assert_eq!(flags(GENERIC_READ, original, false), original);
        let overlapped = original | FILE_FLAG_OVERLAPPED;
        assert_eq!(flags(GENERIC_READ, overlapped, true), overlapped);
        for write in [GENERIC_WRITE, GENERIC_ALL, FILE_WRITE_DATA, FILE_APPEND_DATA] {
            assert_eq!(flags(GENERIC_READ | write, original, true), original);
        }

        let params = CREATEFILE2_EXTENDED_PARAMETERS {
            dwSize: size_of::<CREATEFILE2_EXTENDED_PARAMETERS>() as u32,
            dwFileAttributes: 0x80,
            dwFileFlags: FILE_FLAG_NO_BUFFERING | FILE_FLAG_RANDOM_ACCESS,
            ..Default::default()
        };
        let copy = unsafe { extended(GENERIC_READ, &params, true) }.unwrap();
        assert_eq!(copy.dwFileFlags, 0);
        assert_eq!(copy.dwFileAttributes, params.dwFileAttributes);
        assert_eq!(params.dwFileFlags, FILE_FLAG_NO_BUFFERING | FILE_FLAG_RANDOM_ACCESS);
        assert!(unsafe { extended(GENERIC_READ, &params, false) }.is_none());
        assert!(unsafe { extended(GENERIC_READ, std::ptr::null(), true) }.is_none());
        let short = CREATEFILE2_EXTENDED_PARAMETERS { dwSize: 4, ..params };
        assert!(unsafe { extended(GENERIC_READ, &short, true) }.is_none());
    }
}

pub extern "system" fn CreateFileW(
    path: *const u16,
    access: u32,
    share: u32,
    security: *const c_void,
    disposition: u32,
    flags: u32,
    template: Handle,
) -> Handle {
    let p = wide(path);
    let flags = title_io::flags(access, flags, title_io::buffered());
    host!("kernel32.dll", "CreateFileW": extern "system" fn(*const u16, u32, u32, *const c_void, u32, u32, Handle) -> Handle)(
        p.ptr(),
        access,
        share,
        security,
        disposition,
        flags,
        template,
    )
}

pub extern "system" fn CreateFileA(
    path: *const c_char,
    access: u32,
    share: u32,
    security: *const c_void,
    disposition: u32,
    flags: u32,
    template: Handle,
) -> Handle {
    let flags = title_io::flags(access, flags, title_io::buffered());
    match narrow(path) {
        Some(p) => {
            host!("kernel32.dll", "CreateFileW": extern "system" fn(*const u16, u32, u32, *const c_void, u32, u32, Handle) -> Handle)(
                p.as_ptr(),
                access,
                share,
                security,
                disposition,
                flags,
                template,
            )
        }
        None => {
            host!("kernel32.dll", "CreateFileA": extern "system" fn(*const c_char, u32, u32, *const c_void, u32, u32, Handle) -> Handle)(
                path,
                access,
                share,
                security,
                disposition,
                flags,
                template,
            )
        }
    }
}

pub extern "system" fn CreateFile2(
    path: *const u16,
    access: u32,
    share: u32,
    disposition: u32,
    params: *const c_void,
) -> Handle {
    let p = wide(path);
    let copy = unsafe { title_io::extended(access, params.cast(), title_io::buffered()) };
    let params = copy.as_ref().map_or(params, |p| std::ptr::from_ref(p).cast());
    host!("kernel32.dll", "CreateFile2": extern "system" fn(*const u16, u32, u32, u32, *const c_void) -> Handle)(
        p.ptr(),
        access,
        share,
        disposition,
        params,
    )
}

pub extern "system" fn DeleteFileA(path: *const c_char) -> i32 {
    match narrow(path) {
        Some(p) => {
            host!("kernel32.dll", "DeleteFileW": extern "system" fn(*const u16) -> i32)(p.as_ptr())
        }
        None => {
            host!("kernel32.dll", "DeleteFileA": extern "system" fn(*const c_char) -> i32)(path)
        }
    }
}

pub extern "system" fn DeleteFileW(path: *const u16) -> i32 {
    let p = wide(path);
    host!("kernel32.dll", "DeleteFileW": extern "system" fn(*const u16) -> i32)(p.ptr())
}

pub extern "system" fn RemoveDirectoryW(path: *const u16) -> i32 {
    let p = wide(path);
    host!("kernel32.dll", "RemoveDirectoryW": extern "system" fn(*const u16) -> i32)(p.ptr())
}

pub extern "system" fn SetFileAttributesW(path: *const u16, attributes: u32) -> i32 {
    let p = wide(path);
    host!("kernel32.dll", "SetFileAttributesW": extern "system" fn(*const u16, u32) -> i32)(
        p.ptr(),
        attributes,
    )
}

pub extern "system" fn GetFileAttributesA(path: *const c_char) -> u32 {
    match narrow(path) {
        Some(p) => {
            host!("kernel32.dll", "GetFileAttributesW": extern "system" fn(*const u16) -> u32)(
                p.as_ptr(),
            )
        }
        None => {
            host!("kernel32.dll", "GetFileAttributesA": extern "system" fn(*const c_char) -> u32)(
                path,
            )
        }
    }
}

pub extern "system" fn CreateDirectoryW(path: *const u16, security: *const c_void) -> i32 {
    let p = wide(path);
    host!("kernel32.dll", "CreateDirectoryW": extern "system" fn(*const u16, *const c_void) -> i32)(
        p.ptr(),
        security,
    )
}

pub extern "system" fn GetFileAttributesExW(
    path: *const u16,
    level: i32,
    info: *mut c_void,
) -> i32 {
    let p = wide(path);
    host!("kernel32.dll", "GetFileAttributesExW": extern "system" fn(*const u16, i32, *mut c_void) -> i32)(
        p.ptr(),
        level,
        info,
    )
}

pub extern "system" fn GetFileAttributesW(path: *const u16) -> u32 {
    let p = wide(path);
    host!("kernel32.dll", "GetFileAttributesW": extern "system" fn(*const u16) -> u32)(p.ptr())
}

pub extern "system" fn GetDiskFreeSpaceExW(
    path: *const u16,
    available: *mut u64,
    total: *mut u64,
    free: *mut u64,
) -> i32 {
    let p = wide(path);
    host!("kernel32.dll", "GetDiskFreeSpaceExW": extern "system" fn(*const u16, *mut u64, *mut u64, *mut u64) -> i32)(
        p.ptr(),
        available,
        total,
        free,
    )
}

pub extern "system" fn GetDiskFreeSpaceW(
    root: *const u16,
    sectors_per_cluster: *mut u32,
    bytes_per_sector: *mut u32,
    free_clusters: *mut u32,
    clusters: *mut u32,
) -> i32 {
    let mut p = wide(root);
    if let Some(host) = &mut p.1
        && let [letter, colon, sep, ..] = host[..]
        && colon == u16::from(b':')
        && SLASHES.contains(&sep)
    {
        *host = vec![letter, colon, sep, 0];
    }
    host!("kernel32.dll", "GetDiskFreeSpaceW": extern "system" fn(*const u16, *mut u32, *mut u32, *mut u32, *mut u32) -> i32)(
        p.ptr(),
        sectors_per_cluster,
        bytes_per_sector,
        free_clusters,
        clusters,
    )
}

pub extern "system" fn FindFirstFileW(path: *const u16, data: *mut c_void) -> Handle {
    let p = wide(path);
    host!("kernel32.dll", "FindFirstFileW": extern "system" fn(*const u16, *mut c_void) -> Handle)(
        p.ptr(),
        data,
    )
}

pub extern "system" fn FindFirstFileExW(
    path: *const u16,
    level: i32,
    data: *mut c_void,
    search: i32,
    filter: *mut c_void,
    flags: u32,
) -> Handle {
    let p = wide(path);
    host!("kernel32.dll", "FindFirstFileExW": extern "system" fn(*const u16, i32, *mut c_void, i32, *mut c_void, u32) -> Handle)(
        p.ptr(),
        level,
        data,
        search,
        filter,
        flags,
    )
}

pub extern "system" fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32 {
    let (from, to) = (wide(from), wide(to));
    host!("kernel32.dll", "MoveFileExW": extern "system" fn(*const u16, *const u16, u32) -> i32)(
        from.ptr(),
        to.ptr(),
        flags,
    )
}

pub extern "system" fn SetCurrentDirectoryA(path: *const c_char) -> i32 {
    match narrow(path) {
        Some(p) => {
            host!("kernel32.dll", "SetCurrentDirectoryW": extern "system" fn(*const u16) -> i32)(
                p.as_ptr(),
            )
        }
        None => {
            host!("kernel32.dll", "SetCurrentDirectoryA": extern "system" fn(*const c_char) -> i32)(
                path,
            )
        }
    }
}

pub extern "C" fn _wfopen(path: *const u16, mode: *const u16) -> File {
    let p = wide(path);
    host!("ucrtbase.dll", "_wfopen": extern "C" fn(*const u16, *const u16) -> File)(p.ptr(), mode)
}

pub extern "C" fn _wfopen_s(out: *mut File, path: *const u16, mode: *const u16) -> i32 {
    let p = wide(path);
    host!("ucrtbase.dll", "_wfopen_s": extern "C" fn(*mut File, *const u16, *const u16) -> i32)(
        out,
        p.ptr(),
        mode,
    )
}

pub extern "C" fn _wfsopen(path: *const u16, mode: *const u16, share: i32) -> File {
    let p = wide(path);
    host!("ucrtbase.dll", "_wfsopen": extern "C" fn(*const u16, *const u16, i32) -> File)(
        p.ptr(),
        mode,
        share,
    )
}

pub extern "system" fn ReadFile(
    file: *mut c_void,
    buffer: *mut u8,
    len: u32,
    read: *mut u32,
    overlapped: *mut c_void,
) -> i32 {
    use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, GetLastError, SetLastError};
    if let Some(delay) = super::dstorage::io_delay() {
        std::thread::sleep(delay);
    }
    coroq_gpu::kernel_write_begins(buffer as usize, len as usize);
    let (done, error) = {
        let _asked = waits::Asked::read(len);
        let _held = coroq_gpu::title_memory_reading(buffer as usize, len as usize);
        #[cfg(feature = "diagnostics")]
        let began = std::time::Instant::now();
        let done = host!("kernel32.dll", "ReadFile": extern "system" fn(*mut c_void, *mut u8, u32, *mut u32, *mut c_void) -> i32)(
            file, buffer, len, read, overlapped,
        );
        let error = unsafe { GetLastError() };
        #[cfg(feature = "diagnostics")]
        title_io::read(len, began.elapsed().as_nanos() as u64);
        if done == 0 && error == ERROR_IO_PENDING {
            coroq_gpu::memory::unified::written_later(buffer as usize, len as usize);
        }
        (done, error)
    };
    if done == 0 && error == ERROR_IO_PENDING {
        static PENDING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = PENDING.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::warn!(
                n,
                len,
                buffer = format_args!("{:#x}", buffer as usize),
                "ReadFile: an overlapped read into title memory completes later; its consumers are told before its bytes are in"
            );
        }
        coroq_gpu::kernel_writes_later(buffer as usize, len as usize);
    }
    coroq_gpu::kernel_wrote(buffer as usize, len as usize);
    unsafe { SetLastError(error) };
    done
}

pub extern "C" fn fread(buffer: *mut u8, size: usize, count: usize, stream: File) -> usize {
    let read = host!("ucrtbase.dll", "fread": extern "C" fn(*mut u8, usize, usize, File) -> usize);
    let total = size.saturating_mul(count);
    if buffer.is_null() || total == 0 {
        return read(buffer, size, count, stream);
    }
    const CHUNK: usize = 1 << 20;
    let mut beside = vec![0u8; total.min(CHUNK)];
    let mut done = 0;
    while done < total {
        let want = (total - done).min(CHUNK);
        let n = read(beside.as_mut_ptr(), 1, want, stream);
        if n > 0 {
            coroq_gpu::kernel_write_begins(buffer as usize + done, n);
            unsafe { std::ptr::copy_nonoverlapping(beside.as_ptr(), buffer.add(done), n) };
            coroq_gpu::kernel_wrote(buffer as usize + done, n);
            done += n;
        }
        if n < want {
            break;
        }
    }
    done / size
}

pub extern "C" fn fopen(path: *const c_char, mode: *const c_char) -> File {
    match narrow(path) {
        Some(p) => host!("ucrtbase.dll", "_wfopen": extern "C" fn(*const u16, *const u16) -> File)(
            p.as_ptr(),
            widen(mode).as_ptr(),
        ),
        None => {
            host!("ucrtbase.dll", "fopen": extern "C" fn(*const c_char, *const c_char) -> File)(
                path, mode,
            )
        }
    }
}

pub extern "C" fn fopen_s(out: *mut File, path: *const c_char, mode: *const c_char) -> i32 {
    match narrow(path) {
        Some(p) => {
            host!("ucrtbase.dll", "_wfopen_s": extern "C" fn(*mut File, *const u16, *const u16) -> i32)(
                out,
                p.as_ptr(),
                widen(mode).as_ptr(),
            )
        }
        None => {
            host!("ucrtbase.dll", "fopen_s": extern "C" fn(*mut File, *const c_char, *const c_char) -> i32)(
                out, path, mode,
            )
        }
    }
}

pub extern "C" fn _open(path: *const c_char, flags: i32, mode: i32) -> i32 {
    match narrow(path) {
        Some(p) => host!("ucrtbase.dll", "_wopen": extern "C" fn(*const u16, i32, i32) -> i32)(
            p.as_ptr(),
            flags,
            mode,
        ),
        None => host!("ucrtbase.dll", "_open": extern "C" fn(*const c_char, i32, i32) -> i32)(
            path, flags, mode,
        ),
    }
}

pub extern "C" fn _wopen(path: *const u16, flags: i32, mode: i32) -> i32 {
    let p = wide(path);
    host!("ucrtbase.dll", "_wopen": extern "C" fn(*const u16, i32, i32) -> i32)(
        p.ptr(),
        flags,
        mode,
    )
}

pub extern "C" fn _wstat64(path: *const u16, stat: *mut c_void) -> i32 {
    let p = wide(path);
    host!("ucrtbase.dll", "_wstat64": extern "C" fn(*const u16, *mut c_void) -> i32)(p.ptr(), stat)
}

pub extern "C" fn _stat64i32(path: *const c_char, stat: *mut c_void) -> i32 {
    match narrow(path) {
        Some(p) => {
            host!("ucrtbase.dll", "_wstat64i32": extern "C" fn(*const u16, *mut c_void) -> i32)(
                p.as_ptr(),
                stat,
            )
        }
        None => {
            host!("ucrtbase.dll", "_stat64i32": extern "C" fn(*const c_char, *mut c_void) -> i32)(
                path, stat,
            )
        }
    }
}

pub extern "C" fn remove(path: *const c_char) -> i32 {
    match narrow(path) {
        Some(p) => host!("ucrtbase.dll", "_wremove": extern "C" fn(*const u16) -> i32)(p.as_ptr()),
        None => host!("ucrtbase.dll", "remove": extern "C" fn(*const c_char) -> i32)(path),
    }
}

pub extern "C" fn _wchmod(path: *const u16, mode: i32) -> i32 {
    let p = wide(path);
    host!("ucrtbase.dll", "_wchmod": extern "C" fn(*const u16, i32) -> i32)(p.ptr(), mode)
}

pub extern "C" fn _wutime64(path: *const u16, times: *mut c_void) -> i32 {
    let p = wide(path);
    host!("ucrtbase.dll", "_wutime64": extern "C" fn(*const u16, *mut c_void) -> i32)(
        p.ptr(),
        times,
    )
}

const FIOPEN: &str = "?_Fiopen@std@@YAPEAU_iobuf@@PEBDHH@Z";
const FIOPEN_WIDE: &str = "?_Fiopen@std@@YAPEAU_iobuf@@PEB_WHH@Z";

extern "C" fn fiopen_wide(path: *const u16, mode: i32, protection: i32) -> File {
    let p = wide(path);
    host!("msvcp140.dll", "?_Fiopen@std@@YAPEAU_iobuf@@PEB_WHH@Z": extern "C" fn(*const u16, i32, i32) -> File)(
        p.ptr(),
        mode,
        protection,
    )
}

extern "C" fn fiopen(path: *const c_char, mode: i32, protection: i32) -> File {
    match narrow(path) {
        Some(p) => {
            host!("msvcp140.dll", "?_Fiopen@std@@YAPEAU_iobuf@@PEB_WHH@Z": extern "C" fn(*const u16, i32, i32) -> File)(
                p.as_ptr(),
                mode,
                protection,
            )
        }
        None => {
            host!("msvcp140.dll", "?_Fiopen@std@@YAPEAU_iobuf@@PEBDHH@Z": extern "C" fn(*const c_char, i32, i32) -> File)(
                path, mode, protection,
            )
        }
    }
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "files",
        dlls: &[
            "kernel32.dll",
            "kernelbase.dll",
            "api-ms-win-core-file-*",
            "api-ms-win-core-processenvironment-*",
            "ucrtbase.dll",
            "api-ms-win-crt-stdio-*",
            "api-ms-win-crt-filesystem-*",
            "api-ms-win-crt-time-*",
            "msvcp140.dll",
        ],
        exports: vec![
            hle_export!(ReadFile),
            hle_export!(fread),
            hle_export!(CreateFileW),
            hle_export!(CreateFileA),
            hle_export!(CreateFile2),
            hle_export!(DeleteFileA),
            hle_export!(DeleteFileW),
            hle_export!(RemoveDirectoryW),
            hle_export!(SetFileAttributesW),
            hle_export!(GetFileAttributesA),
            hle_export!(CreateDirectoryW),
            hle_export!(GetFileAttributesW),
            hle_export!(GetFileAttributesExW),
            hle_export!(GetDiskFreeSpaceExW),
            hle_export!(GetDiskFreeSpaceW),
            hle_export!(FindFirstFileW),
            hle_export!(FindFirstFileExW),
            hle_export!(MoveFileExW),
            hle_export!(SetCurrentDirectoryA),
            hle_export!(_wfopen),
            hle_export!(_wfopen_s),
            hle_export!(_wfsopen),
            hle_export!(fopen),
            hle_export!(fopen_s),
            hle_export!(_open),
            hle_export!(_wopen),
            hle_export!(_wstat64),
            hle_export!(_stat64i32),
            hle_export!(remove),
            hle_export!(_wchmod),
            hle_export!(_wutime64),
            HleExport {
                name: FIOPEN,
                address: fiopen as *const () as usize,
            },
            HleExport {
                name: FIOPEN_WIDE,
                address: fiopen_wide as *const () as usize,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_path(root: &str, prefix: &[u16], tail: &str, expected: &str) {
        let root = encode_root(Path::new(root));
        let tail: Vec<_> = tail.encode_utf16().collect();
        let actual = mounted_path(prefix, &root, &tail);
        assert_eq!(String::from_utf16(&actual).unwrap(), format!("{expected}\0"));
    }

    #[test]
    fn a_drive_root_gives_its_own_separator() {
        for tail in [r"\dir/name", "/dir/name", "dir/name"] {
            check_path(r"C:\", &LONG_PREFIX, tail, r"\\?\C:\dir\name");
            check_path(r"C:\", &[], tail, r"C:\dir\name");
        }
        check_path(r"C:\", &LONG_PREFIX, "", r"\\?\C:\");
        check_path(r"C:\", &[], "", r"C:\");
        for tail in [r"\name", "name"] {
            check_path(r"C:\game", &LONG_PREFIX, tail, r"\\?\C:\game\name");
            check_path(r"C:\game", &[], tail, r"C:\game\name");
        }
        check_path(r"C:\game", &[], "", r"C:\game\");
    }

    #[test]
    fn a_tail_never_climbs_above_the_mounted_root() {
        for tail in [r"\a\..\..\..\b", r"..\..\b", r"/a/./..//b"] {
            check_path(r"C:\game", &[], tail, r"C:\game\b");
            check_path(r"C:\game", &LONG_PREFIX, tail, r"\\?\C:\game\b");
            check_path(r"C:\", &[], tail, r"C:\b");
        }
        check_path(r"C:\game", &[], r"\..\..", r"C:\game");
        check_path(r"C:\game", &[], r"\a\..\", r"C:\game\");
        check_path(r"C:\game", &[], "/a/./b/", r"C:\game\a\b\");
        check_path(r"\\?\C:\", &LONG_PREFIX, "/../", r"\\?\C:\");
    }

    #[test]
    fn unc_and_long_paths_clean_the_same_tail_once() {
        let root = r"\\server\share\game";
        check_path(root, &[], r"..\a/./b/", r"\\server\share\game\a\b\");
        check_path(root, &LONG_PREFIX, r"..\a/./b/", r"\\?\UNC\server\share\game\a\b\");
        let long = format!("{}../../last/", "a/../".repeat(60));
        check_path(root, &[], &long, r"\\?\UNC\server\share\game\last\");
        check_path(r"\\?\UNC\server\share\game", &LONG_PREFIX, &long, r"\\?\UNC\server\share\game\last\");
        check_path(r"C:\", &[], &long, r"\\?\C:\last\");
    }

    #[test]
    fn overlong_paths_pass_through() {
        let mut wide_path = vec![u16::from(b'x'); PATH_CAP];
        wide_path.push(0);
        assert_eq!(wide(wide_path.as_ptr()).ptr(), wide_path.as_ptr());
        let mut ansi = vec![b'x'; PATH_CAP];
        ansi.push(0);
        assert_eq!(narrow(ansi.as_ptr().cast()), None);
    }

    #[test]
    fn a_drive_root_names_the_same_file_across_the_long_form_threshold() {
        let relative = "a".repeat(LONG_FORM_AT - r"C:\game\".len());
        check_path(r"C:\game", &[], &relative, &format!(r"\\?\C:\game\{relative}"));
        let name = "a".repeat(LONG_FORM_AT - 1 - r"C:\dir/".len());
        check_path(r"C:\", &[], &format!("dir/{name}"), &format!(r"C:\dir\{name}"));
        check_path(r"C:\", &[], &format!(r"\dir/{name}"), &format!(r"\\?\C:\dir\{name}"));
    }
}
