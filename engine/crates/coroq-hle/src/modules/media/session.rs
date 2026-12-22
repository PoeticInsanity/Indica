// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use super::audio_endpoint::{self as endpoint, CLSID_ENUMERATOR, CONSOLE, Guid, Host, IID_ENUMERATOR, RENDER, guid};
use super::outputs;
use crate::modules::system::xgameruntime::HRESULT;

const IID_SESSION_MANAGER: Guid =
    guid(0xBFA9_71F1, 0x4D5E, 0x40BB, [0x93, 0x5E, 0x96, 0x70, 0x39, 0xBF, 0xBE, 0xE4]);
const ALL: u32 = 0x17;

struct VolumeChoice {
    volume: Option<u8>,
    mute_unfocused: bool,
}

static WANTED: Mutex<VolumeChoice> = Mutex::new(VolumeChoice {
    volume: None,
    mute_unfocused: false,
});

fn wanted() -> std::sync::MutexGuard<'static, VolumeChoice> {
    WANTED.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn configure(volume: Option<u8>, mute_unfocused: bool) {
    let mut w = wanted();
    w.volume = volume;
    w.mute_unfocused = mute_unfocused;
    if endpoint::on() {
        tracing::info!(
            volume = ?volume,
            mute_unfocused,
            "audio output: the game's volume and its mute out of focus (COROQ_AUDIO_PROXY)"
        );
    }
}

pub fn volume() -> Option<u8> {
    wanted().volume
}

pub fn mute_unfocused() -> bool {
    wanted().mute_unfocused
}

pub fn set_volume(volume: u8) {
    wanted().volume = Some(volume.min(100));
    start();
}

pub fn clear_volume() {
    wanted().volume = None;
}

pub fn set_mute_unfocused(on: bool) {
    wanted().mute_unfocused = on;
    start();
}

pub(super) fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    if !endpoint::on() || STARTED.get().is_some() {
        return;
    }
    {
        let w = wanted();
        if w.volume.is_none() && !w.mute_unfocused {
            return;
        }
    }
    STARTED.get_or_init(|| {
        if let Err(e) = std::thread::Builder::new().name("coroq audio session".into()).spawn(watch) {
            tracing::warn!("audio output: the game's volume is not set ({e})");
        }
    });
}

fn focused() -> bool {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut process = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
        process == GetCurrentProcessId()
    }
}

fn combase<F: Copy>(name: &str) -> Option<F> {
    let address = crate::host::function("combase.dll", name)?;
    Some(unsafe { std::mem::transmute_copy(&address) })
}

fn watch() {
    type Init = extern "system" fn(*const c_void, u32) -> HRESULT;
    type Create = extern "system" fn(*const Guid, *mut c_void, u32, *const Guid, *mut *mut c_void) -> HRESULT;
    let (Some(init), Some(create)) = (combase::<Init>("CoInitializeEx"), combase::<Create>("CoCreateInstance")) else {
        tracing::warn!("audio output: no COM in this process: the game's volume is not set");
        return;
    };
    init(std::ptr::null(), 0);
    let mut enumerator: *mut c_void = std::ptr::null_mut();
    if create(&CLSID_ENUMERATOR, std::ptr::null_mut(), ALL, &IID_ENUMERATOR, &mut enumerator) < 0 || enumerator.is_null() {
        tracing::warn!("audio output: no device enumerator: the game's volume is not set");
        return;
    }
    let enumerator: *mut Host = enumerator.cast();
    let mut device_seen: Option<Option<Vec<u16>>> = None;
    let mut volume_object: *mut Host = std::ptr::null_mut();
    let (mut set_volume, mut set_mute): (Option<u8>, Option<bool>) = (None, None);
    loop {
        let device = endpoint::current();
        if device_seen.as_ref() != Some(&device) || volume_object.is_null() {
            if !volume_object.is_null() {
                Host::release(volume_object);
            }
            volume_object = session_volume(enumerator, device.as_deref());
            device_seen = Some(device);
            (set_volume, set_mute) = (None, None);
        }
        if !volume_object.is_null() {
            let (volume, mute_unfocused) = {
                let w = wanted();
                (w.volume, w.mute_unfocused)
            };
            if volume.is_some() && volume != set_volume {
                let level = f32::from(volume.unwrap_or(100)) / 100.0;
                let f: extern "system" fn(*mut Host, f32, *const Guid) -> HRESULT =
                    unsafe { Host::method(volume_object, 3) };
                if f(volume_object, level, std::ptr::null()) >= 0 {
                    set_volume = volume;
                }
            }
            let mute = mute_unfocused && !focused();
            if (mute_unfocused || set_mute == Some(true)) && Some(mute) != set_mute {
                let f: extern "system" fn(*mut Host, i32, *const Guid) -> HRESULT =
                    unsafe { Host::method(volume_object, 5) };
                if f(volume_object, i32::from(mute), std::ptr::null()) >= 0 {
                    set_mute = Some(mute);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

pub fn outputs() -> Vec<(String, String)> {
    static CACHE: Mutex<Option<(std::time::Instant, Vec<(String, String)>)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, list)) = cache.as_ref()
        && at.elapsed() < Duration::from_secs(2)
    {
        return list.clone();
    }
    let list = std::thread::Builder::new()
        .name("coroq audio outputs".into())
        .spawn(list_outputs)
        .ok()
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    *cache = Some((std::time::Instant::now(), list.clone()));
    list
}

fn list_outputs() -> Vec<(String, String)> {
    type Init = extern "system" fn(*const c_void, u32) -> HRESULT;
    type Uninit = extern "system" fn();
    type Create = extern "system" fn(*const Guid, *mut c_void, u32, *const Guid, *mut *mut c_void) -> HRESULT;
    let (Some(init), Some(uninit), Some(create)) = (
        combase::<Init>("CoInitializeEx"),
        combase::<Uninit>("CoUninitialize"),
        combase::<Create>("CoCreateInstance"),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if init(std::ptr::null(), 0) < 0 {
        return out;
    }
    let mut enumerator: *mut c_void = std::ptr::null_mut();
    if create(&CLSID_ENUMERATOR, std::ptr::null_mut(), ALL, &IID_ENUMERATOR, &mut enumerator) >= 0 && !enumerator.is_null() {
        let enumerator: *mut Host = enumerator.cast();
        let mut collection: *mut c_void = std::ptr::null_mut();
        let list: extern "system" fn(*mut Host, u32, u32, *mut *mut c_void) -> HRESULT =
            unsafe { Host::method(enumerator, 3) };
        if list(enumerator, RENDER, 1, &mut collection) >= 0 && !collection.is_null() {
            let collection: *mut Host = collection.cast();
            let mut count = 0u32;
            let get_count: extern "system" fn(*mut Host, *mut u32) -> HRESULT = unsafe { Host::method(collection, 3) };
            let item: extern "system" fn(*mut Host, u32, *mut *mut c_void) -> HRESULT = unsafe { Host::method(collection, 4) };
            if get_count(collection, &mut count) >= 0 {
                for i in 0..count.min(64) {
                    let mut device: *mut c_void = std::ptr::null_mut();
                    if item(collection, i, &mut device) < 0 || device.is_null() {
                        continue;
                    }
                    let device: *mut Host = device.cast();
                    if let Some(entry) = describe(device) {
                        out.push(entry);
                    }
                    Host::release(device);
                }
            }
            Host::release(collection);
        }
        Host::release(enumerator);
    }
    uninit();
    out
}

fn describe(device: *mut Host) -> Option<(String, String)> {
    let mut id: *mut u16 = std::ptr::null_mut();
    let get_id: extern "system" fn(*mut Host, *mut *mut u16) -> HRESULT = unsafe { Host::method(device, 5) };
    if get_id(device, &mut id) < 0 || id.is_null() {
        return None;
    }
    let id_text = unsafe { outputs::wide_text(id) };
    if let Some(free) = combase::<extern "system" fn(*mut c_void)>("CoTaskMemFree") {
        free(id.cast());
    }
    Some((id_text, outputs::friendly_name(device).unwrap_or_default()))
}

fn session_volume(enumerator: *mut Host, id: Option<&[u16]>) -> *mut Host {
    let mut device: *mut c_void = std::ptr::null_mut();
    let hr = match id {
        Some(id) => {
            let id: Vec<u16> = id.iter().copied().chain([0]).collect();
            let f: extern "system" fn(*mut Host, *const u16, *mut *mut c_void) -> HRESULT =
                unsafe { Host::method(enumerator, 5) };
            f(enumerator, id.as_ptr(), &mut device)
        }
        None => {
            let f: extern "system" fn(*mut Host, u32, u32, *mut *mut c_void) -> HRESULT =
                unsafe { Host::method(enumerator, 4) };
            f(enumerator, RENDER, CONSOLE, &mut device)
        }
    };
    if hr < 0 || device.is_null() {
        return std::ptr::null_mut();
    }
    let device: *mut Host = device.cast();
    let mut manager: *mut c_void = std::ptr::null_mut();
    let activate: extern "system" fn(*mut Host, *const Guid, u32, *mut c_void, *mut *mut c_void) -> HRESULT =
        unsafe { Host::method(device, 3) };
    let hr = activate(device, &IID_SESSION_MANAGER, ALL, std::ptr::null_mut(), &mut manager);
    Host::release(device);
    if hr < 0 || manager.is_null() {
        return std::ptr::null_mut();
    }
    let manager: *mut Host = manager.cast();
    let mut volume: *mut c_void = std::ptr::null_mut();
    let f: extern "system" fn(*mut Host, *const Guid, u32, *mut *mut c_void) -> HRESULT =
        unsafe { Host::method(manager, 4) };
    let hr = f(manager, std::ptr::null(), 0, &mut volume);
    Host::release(manager);
    if hr < 0 { std::ptr::null_mut() } else { volume.cast() }
}
