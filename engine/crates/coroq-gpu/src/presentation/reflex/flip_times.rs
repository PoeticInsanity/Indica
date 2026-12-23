// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CString, c_char, c_void};
use std::io::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows_sys::Win32::System::Performance::QueryPerformanceFrequency;

use super::{make_version, nvapi};

const SWITCH: &str = "COROQ_FLIP_TIMES";
const SAMPLE: Duration = Duration::from_millis(1);
const WRITTEN: Duration = Duration::from_secs(1);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LastFlip {
    version: u32,
    longest_us: u32,
    flags: u32,
    refreshes: u32,
    at: u64,
    token: u32,
    reserved: [u32; 3],
}

const _: () = assert!(size_of::<LastFlip>() == 40);

type DisplayOf = unsafe extern "C" fn(*const c_char, *mut u32) -> i32;
type Read = unsafe extern "C" fn(u32, *mut LastFlip) -> i32;

static DISPLAY: AtomicU32 = AtomicU32::new(0);

fn functions() -> Result<(DisplayOf, Read), String> {
    nvapi::calls()?;
    let query = nvapi::interface()?;
    let display = nvapi::function(query, 0xAE45_7190, "NvAPI_DISP_GetDisplayIdByDisplayName")?;
    let read = nvapi::function(query, 0xB73D_1EE9, "NvAPI_DISP_GetAdaptiveSyncData")?;
    let display = unsafe { std::mem::transmute::<*mut c_void, DisplayOf>(display) };
    Ok((display, unsafe { std::mem::transmute::<*mut c_void, Read>(read) }))
}

fn started() -> Result<DisplayOf, String> {
    let path = std::env::var_os(SWITCH).unwrap_or_default();
    let (ask, read) = functions()?;
    let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let out = std::io::BufWriter::with_capacity(1 << 16, file);
    std::thread::Builder::new()
        .name("coroq-flip-times".into())
        .spawn(move || sample(read, out))
        .map_err(|e| e.to_string())?;
    tracing::info!("flip times: the driver is asked every millisecond when the screen took a picture ({SWITCH})");
    Ok(ask)
}

pub(crate) fn watch(window: HWND) {
    static ASK: OnceLock<Option<DisplayOf>> = OnceLock::new();
    let ask = ASK.get_or_init(|| {
        std::env::var_os(SWITCH).filter(|v| !v.is_empty())?;
        started().inspect_err(|why| nothing(why)).ok()
    });
    let Some(ask) = ask else { return };
    match display_of(*ask, crate::host::adapter::screen_name(window)) {
        Ok(display) => DISPLAY.store(display, Relaxed),
        Err(why) => nothing(&why),
    }
}

fn nothing(why: &str) {
    tracing::warn!("flip times: nothing measured ({SWITCH}): {why}");
}

fn display_of(ask: DisplayOf, name: Option<String>) -> Result<u32, String> {
    let name = CString::new(name.ok_or("the window is on no screen")?).map_err(|e| e.to_string())?;
    let mut display = 0;
    match unsafe { ask(name.as_ptr(), &mut display) } {
        0 => Ok(display),
        status => Err(format!("NvAPI_DISP_GetDisplayIdByDisplayName: status {status}")),
    }
}

fn last_flip(read: Read, display: u32) -> Result<LastFlip, i32> {
    let mut flip = LastFlip { version: make_version::<LastFlip>(), ..LastFlip::default() };
    match unsafe { read(display, &mut flip) } {
        0 => Ok(flip),
        status => Err(status),
    }
}

fn sample(read: Read, mut out: impl Write) {
    let mut hz = 0i64;
    unsafe { QueryPerformanceFrequency(&mut hz) };
    let _ = writeln!(out, "qpc_hz,{hz}\ntoken,shown_qpc,refreshes_of_the_one_before");
    let (mut last, mut written, mut refused) = (None, Instant::now(), false);
    loop {
        std::thread::sleep(SAMPLE);
        let display = DISPLAY.load(Relaxed);
        if display == 0 {
            continue;
        }
        match last_flip(read, display) {
            Ok(flip) => {
                if let Some(row) = another(&mut last, flip) {
                    let _ = writeln!(out, "{row}");
                }
            }
            Err(status) if !refused => {
                refused = true;
                nothing(&format!("NvAPI_DISP_GetAdaptiveSyncData: status {status}"));
            }
            Err(_) => {}
        }
        if written.elapsed() >= WRITTEN {
            written = Instant::now();
            let _ = out.flush();
        }
    }
}

fn another(last: &mut Option<(u32, u64)>, flip: LastFlip) -> Option<String> {
    let this = Some((flip.token, flip.at));
    (std::mem::replace(last, this) != this).then(|| format!("{},{},{}", flip.token, flip.at, flip.refreshes))
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn two_screens(name: *const c_char, display: *mut u32) -> i32 {
        let name = unsafe { std::ffi::CStr::from_ptr(name) };
        let known = [c"\\\\.\\DISPLAY1", c"\\\\.\\DISPLAY2"].iter().position(|&known| known == name);
        let Some(known) = known else { return -6 };
        unsafe { *display = 0x100 + known as u32 };
        0
    }

    unsafe extern "C" fn read(display: u32, flip: *mut LastFlip) -> i32 {
        let flip = unsafe { &mut *flip };
        if flip.version != (40 | 1 << 16) || *flip != (LastFlip { version: flip.version, ..LastFlip::default() }) {
            return -9;
        }
        if display == 0x101 {
            return -104;
        }
        (flip.at, flip.token, flip.refreshes) = (7_138_224_403_093, 3_882_415, 1);
        0
    }

    #[test]
    fn the_driver_is_asked_about_the_screen_of_the_window() {
        let ask = |name: &str| display_of(two_screens, Some(name.to_owned()));
        assert_eq!(ask(r"\\.\DISPLAY2"), Ok(0x101));
        assert_eq!(ask(r"\\.\DISPLAY9"), Err("NvAPI_DISP_GetDisplayIdByDisplayName: status -6".to_owned()));
        assert_eq!(display_of(two_screens, None), Err("the window is on no screen".to_owned()));
        assert_eq!(last_flip(read, 0x100).map(|flip| flip.token), Ok(3_882_415));
        assert_eq!(last_flip(read, 0x101), Err(-104));
    }

    #[test]
    fn each_flip_is_written_once() {
        let mut last = None;
        let flip = last_flip(read, 0x100).expect("a flip");
        let mut rows = |token, refreshes| another(&mut last, LastFlip { token, refreshes, ..flip });
        assert_eq!(rows(3_882_415, 1).as_deref(), Some("3882415,7138224403093,1"));
        assert_eq!(rows(3_882_415, 0), None);
        assert_eq!(rows(3_882_416, 2).as_deref(), Some("3882416,7138224403093,2"));
    }
}
