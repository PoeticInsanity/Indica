// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{c_char, c_void};

use crate::modules::system::xgameruntime::{
    Guid, HRESULT, Interface, Methods, NOT_SUPPORTED, Object, add_ref, missing, put, text,
};

pub const HDR_PROVIDER: Guid = Guid::new(
    0x03f0_fe74,
    0xfdd9,
    0x4e5c,
    [0xb6, 0x30, 0xf9, 0x33, 0x9c, 0x47, 0xac, 0xc5],
);
pub const HDR_IID: Guid = Guid::new(
    0x35f0_7670,
    0x706e,
    0x4bfb,
    [0x94, 0x76, 0x09, 0x07, 0x98, 0xc5, 0xeb, 0xf3],
);
pub const SHELL: Guid = Guid::new(
    0x1b33_9674,
    0x328d,
    0x4283,
    [0xa2, 0x00, 0x31, 0x71, 0xf1, 0x8d, 0x36, 0x39],
);
pub const CAPTURE_PROVIDER: Guid = Guid::new(
    0xa4f1_aee2,
    0x4bf1,
    0x4485,
    [0xb0, 0x08, 0xa7, 0xc2, 0x6d, 0x52, 0xac, 0x27],
);
pub const CAPTURE_IID_2026: Guid = Guid::new(
    0x22e6_72d7,
    0xb4e3,
    0x406c,
    [0xbd, 0x50, 0x8f, 0x0d, 0x25, 0x23, 0x6f, 0x9e],
);

pub static HDR_OBJECT: Object = Object::new("hdr", &HDR_METHODS);
pub static SHELL_OBJECT: Object = Object::new("shell", &SHELL_METHODS);
pub static CAPTURE_OBJECT: Object = Object::new("capture", &CAPTURE_METHODS);

pub const INTERFACES: &[Interface] = &[
    (HDR_PROVIDER, HDR_IID, &HDR_OBJECT),
    (SHELL, SHELL, &SHELL_OBJECT),
    (CAPTURE_PROVIDER, CAPTURE_IID_2026, &CAPTURE_OBJECT),
];

type This = *const Object;

const HDR_ENABLED: u32 = 1;
const HDR_DISABLED: u32 = 2;

extern "system" fn try_enable_hdr_mode(_: This, preference: u32, info: *mut c_void) -> u32 {
    tell_hdr(coroq_gpu::presentation::hdr::answer(preference), info)
}

fn tell_hdr(given: Option<coroq_gpu::presentation::hdr::Luminance>, info: *mut c_void) -> u32 {
    tell_hdr_with(given, info, sdr_range_on())
}

const SDR_RANGE: [f32; 3] = [0.0, 100.0, 100.0];

fn tell_hdr_with(given: Option<coroq_gpu::presentation::hdr::Luminance>, info: *mut c_void, sdr_range: bool) -> u32 {
    let Some(l) = given else {
        if sdr_range && !info.is_null() {
            unsafe { info.cast::<[f32; 3]>().write_unaligned(SDR_RANGE) };
        }
        return HDR_DISABLED;
    };
    if !info.is_null() {
        unsafe { info.cast::<[f32; 3]>().write_unaligned([l.min, l.max, l.full_frame]) };
    }
    HDR_ENABLED
}

fn sdr_range_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("COROQ_HDR_SDR_RANGE").is_ok_and(|v| v.trim() == "0");
        tracing::info!(
            "HDR mode: declined HDR {} (COROQ_HDR_SDR_RANGE=0 leaves the title's display info unwritten)",
            if on { "gives the title an SDR range of 0 to 100 nits" } else { "leaves the title's display info unwritten" }
        );
        on
    })
}

extern "system" fn launch_uri(_: This, _user: *const c_void, uri: *const c_char) -> HRESULT {
    tracing::debug!(uri = text(uri).unwrap_or_default(), "URI: not launched");
    NOT_SUPPORTED
}

extern "system" fn acquire_timeout_deferral(_: This, out: *mut *mut c_void) -> HRESULT {
    use windows_sys::Win32::System::Power::PowerCreateRequest;
    use windows_sys::Win32::System::Threading::{
        POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT,
    };
    if out.is_null() {
        return crate::modules::system::xasync::E_INVALIDARG;
    }
    let mut reason: Vec<u16> = "Title display deferral\0".encode_utf16().collect();
    let mut context = REASON_CONTEXT {
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        ..Default::default()
    };
    context.Reason.SimpleReasonString = reason.as_mut_ptr();
    let request = unsafe { PowerCreateRequest(&context) };
    if request as isize == -1 {
        return last_error_hresult();
    }
    if !crate::modules::system::lifecycle::awake::deferral_taken(request) {
        let hr = last_error_hresult();
        unsafe { windows_sys::Win32::Foundation::CloseHandle(request) };
        return hr;
    }
    put(out, request)
}

extern "system" fn close_timeout_deferral_handle(_: This, handle: *mut c_void) {
    use windows_sys::Win32::Foundation::CloseHandle;
    if !handle.is_null() {
        crate::modules::system::lifecycle::awake::deferral_closed(handle);
        unsafe { CloseHandle(handle) };
    }
}

fn last_error_hresult() -> HRESULT {
    let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
    (0x8007_0000 | (code & 0xffff)) as i32
}

const E_FAIL: HRESULT = 0x8000_4005_u32 as i32;

#[repr(C)]
struct ScreenshotResult {
    local_id: [u8; 250],
    available_formats: u16,
}

const _: () = assert!(size_of::<ScreenshotResult>() == 252);
const _: () = assert!(align_of::<ScreenshotResult>() == 2);
const _: () = assert!(std::mem::offset_of!(ScreenshotResult, available_formats) == 250);

impl ScreenshotResult {
    fn sdr(id: &str) -> Option<ScreenshotResult> {
        const SDR: u16 = 1;
        let mut result = ScreenshotResult { local_id: [0; 250], available_formats: SDR };
        if id.len() >= result.local_id.len() {
            return None;
        }
        result.local_id[..id.len()].copy_from_slice(id.as_bytes());
        Some(result)
    }
}

fn photo_result() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("COROQ_PHOTO_RESULT").is_ok_and(|v| v.trim() == "0");
        tracing::info!(
            "screenshot: the game's capture call {} (COROQ_PHOTO_RESULT=0 saves without waiting and answers \
             not supported)",
            if on { "waits for its PNG and is given its name" } else { "is saved without waiting and answered not supported" }
        );
        on
    })
}

extern "system" fn take_screenshot(_: This, _user: *const c_void, result: *mut ScreenshotResult) -> HRESULT {
    use coroq_gpu::presentation::screenshot;
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    {
        let now = std::time::Instant::now();
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let again = last.is_some_and(|at| now.duration_since(at) < std::time::Duration::from_secs(1));
        *last = Some(now);
        if again {
            return NOT_SUPPORTED;
        }
    }
    if !photo_result() {
        screenshot::request("the game");
        return NOT_SUPPORTED;
    }
    if result.is_null() {
        return crate::modules::system::xasync::E_INVALIDARG;
    }
    let taken = screenshot::take_and_wait("the game")
        .and_then(|name| ScreenshotResult::sdr(&name).ok_or(screenshot::NotWaited::Later("the file's name is too long")));
    match taken {
        Ok(taken) => put(result, taken),
        Err(screenshot::NotWaited::Later(why)) => {
            tracing::info!(why, "screenshot: the game's capture call is answered without waiting; the PNG is still saved");
            NOT_SUPPORTED
        }
        Err(screenshot::NotWaited::Failed(why)) => {
            tracing::warn!(why, "screenshot: the game's capture call is told it failed");
            E_FAIL
        }
    }
}

static HDR_METHODS: Methods<5> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    missing::<3> as *const (),
    try_enable_hdr_mode as *const (),
]);

static SHELL_METHODS: Methods<6> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    launch_uri as *const (),
    acquire_timeout_deferral as *const (),
    close_timeout_deferral_handle as *const (),
]);

static CAPTURE_METHODS: Methods<6> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    missing::<3> as *const (),
    missing::<4> as *const (),
    take_screenshot as *const (),
]);

#[cfg(test)]
mod sdr_range_tests {
    use super::*;

    #[test]
    fn declined_hdr_writes_the_sdr_range() {
        let mut out = [-1.0f32; 3];
        assert_eq!(tell_hdr_with(None, out.as_mut_ptr().cast(), true), HDR_DISABLED);
        assert_eq!(out, [0.0, 100.0, 100.0]);
        assert_eq!(tell_hdr_with(None, std::ptr::null_mut(), true), HDR_DISABLED);
        let mut kept = [-1.0f32; 3];
        assert_eq!(tell_hdr_with(None, kept.as_mut_ptr().cast(), false), HDR_DISABLED);
        assert_eq!(kept, [-1.0; 3]);
    }

    #[test]
    fn granted_hdr_writes_the_display_range() {
        let mut out = [-1.0f32; 3];
        let given = coroq_gpu::presentation::hdr::Luminance { min: 0.01, max: 1000.0, full_frame: 600.0 };
        assert_eq!(tell_hdr_with(Some(given), out.as_mut_ptr().cast(), true), HDR_ENABLED);
        assert_eq!(out, [0.01, 1000.0, 600.0]);
    }
}
