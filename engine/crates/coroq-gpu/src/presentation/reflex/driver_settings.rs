// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Instant;

use super::nvapi;
use crate::host::vendor_profile;

const SWITCH: &str = "COROQ_DRIVER_SETTINGS";
const MOST_FPS: u32 = 0x1083_5002;
const VSYNC_MODE: u32 = 0x00A8_79CF;
const FRAMES_AHEAD: u32 = 0x007B_A09E;

const PROGRAM_NOT_KNOWN: i32 = -166;
const NOT_SET: i32 = -160;
const TEXT: usize = 2048;
const NUMBER: u32 = 0;

type Handle = *mut c_void;
type Text = [u16; TEXT];

#[repr(C)]
struct Program {
    version: u32,
    predefined: u32,
    names: [Text; 3],
}

#[repr(C)]
struct Setting {
    version: u32,
    name: Text,
    id: u32,
    kind: u32,
    location: u32,
    current_is_predefined: u32,
    predefined_is_valid: u32,
    predefined: [u32; 1025],
    current: [u32; 1025],
}

const _: () = assert!(size_of::<Program>() == 12_296 && size_of::<Setting>() == 12_320);

const fn version_of<T>() -> u32 {
    size_of::<T>() as u32 | 1 << 16
}

type Open = unsafe extern "C" fn(*mut Handle) -> i32;
type Whole = unsafe extern "C" fn(Handle) -> i32;
type Find = unsafe extern "C" fn(Handle, *const u16, *mut Handle, *mut Program) -> i32;
type Global = unsafe extern "C" fn(Handle, *mut Handle) -> i32;
type Get = unsafe extern "C" fn(Handle, Handle, u32, *mut Setting) -> i32;

struct Driver {
    open: Open,
    load: Whole,
    close: Whole,
    find: Find,
    global: Global,
    get: Get,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Found {
    of_the_program: bool,
    most_fps: Option<u32>,
    vsync_mode: Option<u32>,
    frames_ahead: Option<u32>,
}

impl Driver {
    fn new() -> Result<Driver, String> {
        let query = nvapi::interface()?;
        nvapi::initialize(query)?;
        let entry = |id, name| nvapi::function(query, id, name);
        unsafe {
            Ok(Driver {
                open: std::mem::transmute::<Handle, Open>(entry(0x0694_D52E, "NvAPI_DRS_CreateSession")?),
                load: std::mem::transmute::<Handle, Whole>(entry(0x375D_BD6B, "NvAPI_DRS_LoadSettings")?),
                close: std::mem::transmute::<Handle, Whole>(entry(0xDAD9_CFF8, "NvAPI_DRS_DestroySession")?),
                find: std::mem::transmute::<Handle, Find>(entry(0xEEE5_66B2, "NvAPI_DRS_FindApplicationByName")?),
                global: std::mem::transmute::<Handle, Global>(entry(0x617B_FF9F, "NvAPI_DRS_GetCurrentGlobalProfile")?),
                get: std::mem::transmute::<Handle, Get>(entry(0x73BF_8338, "NvAPI_DRS_GetSetting")?),
            })
        }
    }

    fn read(&self, program: &str) -> Result<Found, String> {
        let mut session = std::ptr::null_mut();
        done("NvAPI_DRS_CreateSession", unsafe { (self.open)(&mut session) })?;
        let found = done("NvAPI_DRS_LoadSettings", unsafe { (self.load)(session) }).and_then(|()| self.found(session, program));
        unsafe { (self.close)(session) };
        found
    }

    fn found(&self, session: Handle, program: &str) -> Result<Found, String> {
        let own = self.profile_of(session, program)?;
        let mut global = std::ptr::null_mut();
        done("NvAPI_DRS_GetCurrentGlobalProfile", unsafe { (self.global)(session, &mut global) })?;
        let number = |id| match own.map_or(Ok(None), |own| self.number(session, own, id))? {
            None => self.number(session, global, id),
            own => Ok(own),
        };
        Ok(Found {
            of_the_program: own.is_some(),
            most_fps: number(MOST_FPS)?.filter(|fps| (1..=1023).contains(fps)),
            vsync_mode: number(VSYNC_MODE)?,
            frames_ahead: number(FRAMES_AHEAD)?,
        })
    }

    fn profile_of(&self, session: Handle, program: &str) -> Result<Option<Handle>, String> {
        let mut name: Box<Text> = Box::new([0; TEXT]);
        for (slot, c) in name.iter_mut().take(TEXT - 1).zip(program.encode_utf16()) {
            *slot = c;
        }
        let mut entry = Box::new(Program { version: version_of::<Program>(), predefined: 0, names: [[0; TEXT]; 3] });
        let mut profile = std::ptr::null_mut();
        match unsafe { (self.find)(session, name.as_ptr(), &mut profile, &mut *entry) } {
            PROGRAM_NOT_KNOWN => Ok(None),
            status => done("NvAPI_DRS_FindApplicationByName", status).map(|()| Some(profile)),
        }
    }

    fn number(&self, session: Handle, profile: Handle, id: u32) -> Result<Option<u32>, String> {
        let mut setting = Box::new(Setting {
            version: version_of::<Setting>(),
            name: [0; TEXT],
            id: 0,
            kind: 0,
            location: 0,
            current_is_predefined: 0,
            predefined_is_valid: 0,
            predefined: [0; 1025],
            current: [0; 1025],
        });
        match unsafe { (self.get)(session, profile, id, &mut *setting) } {
            NOT_SET => Ok(None),
            status => done("NvAPI_DRS_GetSetting", status).map(|()| (setting.kind == NUMBER).then_some(setting.current[0])),
        }
    }
}

fn done(call: &str, status: i32) -> Result<(), String> {
    if status == 0 { Ok(()) } else { Err(format!("{call}: status {status}")) }
}

fn as_the_driver_names(path: &str) -> String {
    path.replace('\\', "/")
}

fn vsync_words(mode: Option<u32>) -> &'static str {
    match mode {
        Some(0x4781_4940) => "forced on",
        Some(0x0841_6747) => "forced off",
        Some(0x1888_8888) => "fast sync",
        Some(0x3261_0244 | 0x7127_1021 | 0x1324_5256) => "forced on, one refresh in two or more",
        None | Some(0x6092_5292) => "left to the program",
        Some(_) => "a mode of its own",
    }
}

static MOST_PICTURES: AtomicU32 = AtomicU32::new(0);

pub(crate) fn most_pictures() -> Option<u32> {
    static READ: Once = Once::new();
    READ.call_once(|| {
        if vendor_profile::vendor() != vendor_profile::NVIDIA {
            return;
        }
        if std::env::var(SWITCH).is_ok_and(|v| v.trim() == "0") {
            tracing::info!("NVIDIA's settings are not read ({SWITCH}=0): a limit of pictures set there is not known");
            return;
        }
        let started = std::thread::Builder::new().name("coroq-driver-settings".into()).spawn(read);
        if let Err(e) = started {
            tracing::warn!(error = %e, "NVIDIA's settings are not read: no thread for it");
        }
    });
    Some(MOST_PICTURES.load(Relaxed)).filter(|&fps| fps != 0)
}

fn read() {
    let began = Instant::now();
    let program = std::env::current_exe().map(|path| as_the_driver_names(&path.to_string_lossy())).unwrap_or_default();
    match Driver::new().and_then(|driver| driver.read(&program)) {
        Ok(Found { of_the_program, most_fps, vsync_mode, frames_ahead }) => {
            MOST_PICTURES.store(most_fps.unwrap_or(0), Relaxed);
            tracing::info!(
                of_the_program,
                most_fps = most_fps.unwrap_or(0),
                vsync = vsync_words(vsync_mode),
                vsync_mode = vsync_mode.map(|mode| format!("{mode:#010x}")),
                frames_ahead = frames_ahead.unwrap_or(0),
                took_ms = began.elapsed().as_millis() as u64,
                "NVIDIA's settings for this program: {}, vertical sync {}. While frames are generated, the game itself is kept \
                 just under a limit set there, generated pictures counted ({SWITCH}; read once, when the game starts)",
                most_fps.map_or_else(|| "no limit of pictures".to_owned(), |fps| format!("at most {fps} pictures a second")),
                vsync_words(vsync_mode)
            );
        }
        Err(why) => tracing::info!("NVIDIA's settings could not be read ({SWITCH}): {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const SESSION: usize = 0x10;
    const OURS: usize = 0x20;
    const GLOBAL: usize = 0x30;

    thread_local! {
        static CALLS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }

    fn noted(call: &'static str) {
        CALLS.with_borrow_mut(|calls| calls.push(call));
    }

    unsafe extern "C" fn open(session: *mut Handle) -> i32 {
        noted("open");
        unsafe { *session = SESSION as Handle };
        0
    }

    unsafe extern "C" fn load(session: Handle) -> i32 {
        noted("load");
        if session as usize == SESSION { 0 } else { -1 }
    }

    unsafe extern "C" fn load_fails(_: Handle) -> i32 {
        noted("load");
        -9
    }

    unsafe extern "C" fn close(_: Handle) -> i32 {
        noted("close");
        0
    }

    unsafe extern "C" fn find(_: Handle, name: *const u16, profile: *mut Handle, entry: *mut Program) -> i32 {
        noted("find");
        let name = unsafe { std::slice::from_raw_parts(name, TEXT) };
        assert_eq!(unsafe { (*entry).version }, 0x13008);
        if !String::from_utf16_lossy(name).starts_with("C:/games/ours.exe\0") {
            return PROGRAM_NOT_KNOWN;
        }
        unsafe { *profile = OURS as Handle };
        0
    }

    unsafe extern "C" fn global(_: Handle, profile: *mut Handle) -> i32 {
        noted("global");
        unsafe { *profile = GLOBAL as Handle };
        0
    }

    unsafe extern "C" fn get(_: Handle, profile: Handle, id: u32, setting: *mut Setting) -> i32 {
        let setting = unsafe { &mut *setting };
        assert_eq!(setting.version, 0x13020);
        let value = match (profile as usize, id) {
            (OURS, MOST_FPS) => 138,
            (GLOBAL, MOST_FPS) => 0,
            (GLOBAL, VSYNC_MODE) => 0x4781_4940,
            (OURS, FRAMES_AHEAD) => 1,
            _ => return NOT_SET,
        };
        let bytes = unsafe { std::slice::from_raw_parts_mut(std::ptr::from_mut(setting).cast::<u8>(), 12_320) };
        bytes[8_220..8_224].copy_from_slice(&u32::to_le_bytes(value));
        0
    }

    const DRIVER: Driver = Driver { open, load, close, find, global, get };

    #[test]
    fn the_program_s_own_profile_comes_first_and_the_global_one_fills_what_it_leaves() {
        let ours = Found { of_the_program: true, most_fps: Some(138), vsync_mode: Some(0x4781_4940), frames_ahead: Some(1) };
        assert_eq!(DRIVER.read(&as_the_driver_names(r"C:\games\ours.exe")), Ok(ours));
        assert_eq!(CALLS.take(), ["open", "load", "find", "global", "close"]);
        let global = Found { of_the_program: false, most_fps: None, vsync_mode: Some(0x4781_4940), frames_ahead: None };
        assert_eq!(DRIVER.read("C:/games/another.exe"), Ok(global));
        assert_eq!(CALLS.take(), ["open", "load", "find", "global", "close"]);
    }

    #[test]
    fn a_driver_that_does_not_load_its_settings_is_let_go() {
        let driver = Driver { load: load_fails, ..DRIVER };
        assert_eq!(driver.read("C:/games/ours.exe"), Err("NvAPI_DRS_LoadSettings: status -9".to_owned()));
        assert_eq!(CALLS.take(), ["open", "load", "close"]);
    }

    #[test]
    fn the_words_of_vertical_sync_follow_the_driver_s_numbers() {
        assert_eq!(vsync_words(None), vsync_words(Some(0x6092_5292)));
        assert_eq!(vsync_words(Some(0x4781_4940)), "forced on");
        assert_eq!(vsync_words(Some(0x0841_6747)), "forced off");
        assert_eq!(vsync_words(Some(7)), "a mode of its own");
    }
}
