// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::Relaxed;
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
    CM_Register_Notification, CM_Unregister_Notification, CR_SUCCESS, HCMNOTIFICATION,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetHidGuid;
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_IO_PENDING, ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED};
use windows_sys::Win32::System::Threading::CreateEventW;

use super::{Guide, HOTPLUG, LISTENING, PERIOD, Rgb, STOP, WHITE, announcement, color, packet, wake};

const ANNOUNCE: u32 = 0x4000_1CD0;
const WAIT_MS: u32 = 40;
const READS: usize = 64;
const MONO_REST: Rgb = [128; 3];

unsafe extern "system" fn changed(
    _: HCMNOTIFICATION,
    _: *const c_void,
    _: CM_NOTIFY_ACTION,
    _: *const CM_NOTIFY_EVENT_DATA,
    _: u32,
) -> u32 {
    HOTPLUG.store(true, Relaxed);
    wake();
    0
}

struct Driver {
    file: OwnedHandle,
    event: OwnedHandle,
}

impl Driver {
    fn open() -> std::io::Result<Driver> {
        unsafe {
            let file = CreateFileW(
                windows_sys::core::w!(r"\\.\XboxGIP"),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            );
            if file == INVALID_HANDLE_VALUE || file.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let file = OwnedHandle::from_raw_handle(file);
            let event = CreateEventW(null(), 1, 0, null());
            if event.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Driver { file, event: OwnedHandle::from_raw_handle(event) })
        }
    }

    fn request(&self, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32) -> Option<usize> {
        let file = self.file.as_raw_handle();
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = self.event.as_raw_handle();
        let mut count = 0u32;
        unsafe {
            if start(file, &raw mut overlapped) == 0 && GetLastError() != ERROR_IO_PENDING {
                return None;
            }
            if GetOverlappedResultEx(file, &overlapped, &mut count, WAIT_MS, 0) == 0 {
                CancelIoEx(file, &overlapped);
                GetOverlappedResult(file, &overlapped, &mut count, 1);
                return None;
            }
        }
        Some(count as usize)
    }

    fn discover(&self) -> Vec<([u8; 8], Guide)> {
        let mut devices = Vec::new();
        self.request(|file, overlapped| unsafe {
            DeviceIoControl(file, ANNOUNCE, null(), 0, null_mut(), 0, null_mut(), overlapped)
        });
        let mut buffer = [0u8; 4096];
        for _ in 0..READS {
            if STOP.load(Relaxed) {
                break;
            }
            let size = buffer.len() as u32;
            let at = buffer.as_mut_ptr();
            let Some(read) = self.request(|file, overlapped| unsafe { ReadFile(file, at, size, null_mut(), overlapped) })
            else {
                break;
            };
            if let Some(device) = announcement(&buffer[..read.min(buffer.len())])
                && !devices.contains(&device)
            {
                devices.push(device);
            }
        }
        devices
    }

    fn write(&self, id: [u8; 8], kind: Guide, colour: Rgb) -> bool {
        let Some(bytes) = packet(id, kind, colour) else {
            return false;
        };
        let wrote = self.request(|file, overlapped| unsafe {
            WriteFile(file, bytes.as_ptr(), bytes.len() as u32, null_mut(), overlapped)
        });
        wrote == Some(bytes.len())
    }
}

fn microsoft_paths() -> Vec<Vec<u16>> {
    let mut found = super::super::playstation::hid_paths();
    found.retain(|path| {
        let path = String::from_utf16_lossy(path).to_ascii_lowercase();
        path.contains("vid_045e") || path.contains("vid&0002045e")
    });
    found.sort();
    found
}

fn opened() -> Option<Driver> {
    match Driver::open() {
        Ok(driver) => Some(driver),
        Err(e) => {
            if matches!(e.raw_os_error().map(|code| code as u32), Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)) {
                tracing::info!(%e, "controller lighting: the Xbox pads' driver is held by another program; their Guide button light is left alone");
            }
            None
        }
    }
}

pub(super) fn run() {
    let mut notification: HCMNOTIFICATION = null_mut();
    let mut filter = CM_NOTIFY_FILTER {
        cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
        FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
        ..Default::default()
    };
    let registered = unsafe {
        HidD_GetHidGuid(&mut filter.u.DeviceInterface.ClassGuid);
        CM_Register_Notification(&filter, null(), Some(changed), &mut notification) == CR_SUCCESS
    };
    let mut previous: Option<Vec<Vec<u16>>> = None;
    let mut driver: Option<Driver> = None;
    let mut devices: Vec<([u8; 8], Guide)> = Vec::new();
    let mut last: Option<Rgb> = None;
    let mut sent_at: Option<Instant> = None;
    while !STOP.load(Relaxed) {
        if HOTPLUG.swap(false, Relaxed) {
            let paths = microsoft_paths();
            if previous.as_ref() != Some(&paths) {
                previous = Some(paths);
                driver = opened();
                devices = driver.as_ref().map(Driver::discover).unwrap_or_default();
                LISTENING.store(!devices.is_empty(), Relaxed);
                if !devices.is_empty() {
                    tracing::info!(
                        pads = devices.len(),
                        "controller lighting: the Xbox pads' Guide button light follows the title's colours \
                         (COROQ_XBOX_LED=off leaves it alone)"
                    );
                }
                last = None;
            }
        }
        if let Some(driver) = &driver
            && !devices.is_empty()
            && last != Some(color(false))
        {
            if let Some(wait) = sent_at.and_then(|at| PERIOD.checked_sub(at.elapsed())) {
                thread::park_timeout(wait);
                continue;
            }
            let current = color(false);
            devices.retain(|&(id, kind)| {
                if kind == Guide::Mono && last.is_some_and(|old| old.into_iter().max() == current.into_iter().max()) {
                    return true;
                }
                let ok = driver.write(id, kind, current);
                if !ok {
                    tracing::debug!(?kind, "controller lighting: a Guide button light did not take its colour; left alone until the pad comes back");
                }
                ok
            });
            LISTENING.store(!devices.is_empty(), Relaxed);
            last = Some(current);
            sent_at = Some(Instant::now());
            continue;
        }
        if registered {
            thread::park();
        } else {
            thread::park_timeout(Duration::from_secs(5));
            HOTPLUG.store(true, Relaxed);
        }
    }
    LISTENING.store(false, Relaxed);
    if let Some(driver) = &driver {
        for (id, kind) in devices {
            driver.write(id, kind, if kind == Guide::Mono { MONO_REST } else { WHITE });
        }
    }
    if registered {
        unsafe { CM_Unregister_Notification(notification) };
    }
}
