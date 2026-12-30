// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::Mode;

pub const SWITCH: &str = "COROQ_DOLBY_VISION";
pub const HOLD_SWITCH: &str = "COROQ_DOLBY_VISION_HOLD";
pub const METADATA_SWITCH: &str = "COROQ_DOLBY_VISION_HDR10_METADATA";
pub const MONITOR_SWITCH: &str = "COROQ_DOLBY_VISION_MONITOR";

const WINDOWS_11: u32 = 22000;

pub const DEFAULT_MODE: Mode = Mode::Auto;

const FRESH_FOR: Duration = Duration::from_secs(30);
const ASK_FOR_AT_MOST: Duration = Duration::from_secs(3);

fn flag(value: Option<&str>) -> Option<bool> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" => Some(true),
        "0" | "off" | "false" => Some(false),
        _ => None,
    }
}

fn mode_of(value: Option<&str>) -> Option<Mode> {
    value.and_then(Mode::of_word)
}

pub fn forced() -> Option<Mode> {
    static FORCED: OnceLock<Option<Mode>> = OnceLock::new();
    *FORCED.get_or_init(|| {
        let value = std::env::var(SWITCH).ok();
        let mode = mode_of(value.as_deref());
        if mode.is_none()
            && let Some(value) = value.as_deref().filter(|v| !v.trim().is_empty())
        {
            tracing::warn!(value, "Dolby Vision: {SWITCH} takes auto, on or off; auto");
        }
        mode
    })
}

pub fn asked() -> Mode {
    forced().unwrap_or(DEFAULT_MODE)
}

pub fn hold_asked() -> bool {
    static HOLD: OnceLock<bool> = OnceLock::new();
    *HOLD.get_or_init(|| flag(std::env::var(HOLD_SWITCH).ok().as_deref()).unwrap_or(false))
}

pub fn metadata_kept() -> bool {
    static KEPT: OnceLock<bool> = OnceLock::new();
    *KEPT.get_or_init(|| flag(std::env::var(METADATA_SWITCH).ok().as_deref()).unwrap_or(false))
}

fn asks_the_monitor(value: Option<&str>, build: u32) -> bool {
    flag(value).unwrap_or(build >= WINDOWS_11)
}

fn monitor_asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        asks_the_monitor(std::env::var(MONITOR_SWITCH).ok().as_deref(), crate::platform::windows().build)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    Unknown,
    Sdr,
    Hdr10,
    Hdr10Plus,
    DolbyVision,
}

impl Wire {
    pub const fn word(self) -> &'static str {
        match self {
            Wire::Unknown => "unknown",
            Wire::Sdr => "sdr",
            Wire::Hdr10 => "hdr10",
            Wire::Hdr10Plus => "hdr10plus",
            Wire::DolbyVision => "dolby_vision",
        }
    }

    pub const fn of(eotf: i32, metadata: i32) -> Wire {
        match (eotf, metadata) {
            (_, 3) => Wire::DolbyVision,
            (0, _) => Wire::Sdr,
            (1, 2) => Wire::Hdr10Plus,
            (1, _) => Wire::Hdr10,
            _ => Wire::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sink {
    pub declared: Option<bool>,
    pub wire: Wire,
}

impl Sink {
    pub const UNKNOWN: Sink = Sink { declared: None, wire: Wire::Unknown };
}

pub fn engages(mode: Mode, sink: Sink) -> bool {
    match mode {
        Mode::Off => false,
        Mode::On => true,
        Mode::Auto => sink.wire == Wire::DolbyVision,
    }
}

type Target = (windows::Win32::Foundation::LUID, u32);

fn target_of(name: &str) -> Option<Target> {
    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
        QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
    };
    let (mut paths, mut modes) = (0u32, 0u32);
    if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) }.is_err() {
        return None;
    }
    let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
    let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
    let queried = unsafe {
        QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path.as_mut_ptr(), &mut modes, mode.as_mut_ptr(), None)
    };
    if queried.is_err() {
        return None;
    }
    for p in &path[..(paths as usize).min(path.len())] {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        source.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        source.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
        source.header.adapterId = p.sourceInfo.adapterId;
        source.header.id = p.sourceInfo.id;
        if unsafe { DisplayConfigGetDeviceInfo(&mut source.header) } != 0 {
            continue;
        }
        let end = source.viewGdiDeviceName.iter().position(|&c| c == 0).unwrap_or(32);
        if String::from_utf16_lossy(&source.viewGdiDeviceName[..end]).eq_ignore_ascii_case(name.trim()) {
            return Some((p.targetInfo.adapterId, p.targetInfo.id));
        }
    }
    None
}

fn read(target: Option<Target>) -> windows::core::Result<Vec<(bool, Sink)>> {
    runtime::screens(target, monitor_asked())
}

mod runtime {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    use windows::core::{Error, GUID, HRESULT, IUnknown, Interface, Result};

    use super::{Sink, Target, Wire};
    use crate::platform::proc_address;

    const STATICS: GUID = GUID::from_u128(0x2b6b9446_b999_5535_9d69_53f092c780a1);
    const MONITOR_2: GUID = GUID::from_u128(0x023018e6_cb23_5830_96df_a7bf6e602577);

    const E_POINTER: HRESULT = HRESULT(0x8000_4003_u32 as i32);
    const CO_E_NOTINITIALIZED: HRESULT = HRESULT(0x8004_01F0_u32 as i32);
    const PROC_NOT_FOUND: HRESULT = HRESULT(0x8007_007F_u32 as i32);

    mod slot {
        pub const CREATE: usize = 6;
        pub const READ_STATE: usize = 10;
        pub const STATE: usize = 8;
        pub const VIEWS: usize = 9;
        pub const PATHS: usize = 6;
        pub const TARGET: usize = 7;
        pub const WIRE_FORMAT: usize = 21;
        pub const ADAPTER: usize = 6;
        pub const RELATIVE_ID: usize = 8;
        pub const MONITOR: usize = 15;
        pub const ADAPTER_ID: usize = 6;
        pub const EOTF: usize = 9;
        pub const HDR_METADATA: usize = 10;
        pub const DOLBY_VISION: usize = 6;
        pub const AT: usize = 6;
        pub const SIZE: usize = 7;
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Card {
        low: u32,
        high: i32,
    }

    unsafe fn function<F: Copy>(object: &IUnknown, index: usize) -> F {
        const { assert!(size_of::<F>() == size_of::<usize>()) };
        unsafe {
            let table = *object.as_raw().cast::<*const usize>();
            std::mem::transmute_copy(&*table.add(index))
        }
    }

    unsafe fn object(of: &IUnknown, index: usize) -> Result<Option<IUnknown>> {
        type Get = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let mut out = null_mut();
        unsafe {
            function::<Get>(of, index)(of.as_raw(), &mut out).ok()?;
            Ok((!out.is_null()).then(|| IUnknown::from_raw(out)))
        }
    }

    unsafe fn needed(of: &IUnknown, index: usize) -> Result<IUnknown> {
        unsafe { object(of, index) }?.ok_or_else(|| Error::from_hresult(E_POINTER))
    }

    unsafe fn value<T: Copy + Default>(of: &IUnknown, index: usize) -> Result<T> {
        let mut out = T::default();
        unsafe {
            let get = function::<unsafe extern "system" fn(*mut c_void, *mut T) -> HRESULT>(of, index);
            get(of.as_raw(), &mut out).ok()?;
        }
        Ok(out)
    }

    unsafe fn members(list: &IUnknown) -> Result<Vec<IUnknown>> {
        type At = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT;
        let size: u32 = unsafe { value(list, slot::SIZE) }?;
        let mut all = Vec::new();
        for index in 0..size {
            let mut out = null_mut();
            unsafe {
                function::<At>(list, slot::AT)(list.as_raw(), index, &mut out).ok()?;
                if !out.is_null() {
                    all.push(IUnknown::from_raw(out));
                }
            }
        }
        Ok(all)
    }

    fn statics() -> Result<IUnknown> {
        type Reference = unsafe extern "system" fn(*const u16, u32, *mut [usize; 3], *mut *mut c_void) -> HRESULT;
        type Factory = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
        type Usage = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
        const LIBRARY: &str = "combase.dll";
        let class: Vec<u16> = "Windows.Devices.Display.Core.DisplayManager".encode_utf16().chain([0]).collect();
        let absent = || Error::from_hresult(PROC_NOT_FOUND);
        unsafe {
            let reference = proc_address(LIBRARY, c"WindowsCreateStringReference").ok_or_else(absent)?;
            let reference = std::mem::transmute::<*const c_void, Reference>(reference);
            let factory = proc_address(LIBRARY, c"RoGetActivationFactory").ok_or_else(absent)?;
            let factory = std::mem::transmute::<*const c_void, Factory>(factory);
            let mut header = [0usize; 3];
            let mut name = null_mut();
            reference(class.as_ptr(), class.len() as u32 - 1, &mut header, &mut name).ok()?;
            let mut out = null_mut();
            let mut code = factory(name, &STATICS, &mut out);
            if code == CO_E_NOTINITIALIZED
                && let Some(usage) = proc_address(LIBRARY, c"CoIncrementMTAUsage")
            {
                let mut cookie = null_mut();
                let _ = std::mem::transmute::<*const c_void, Usage>(usage)(&mut cookie);
                code = factory(name, &STATICS, &mut out);
            }
            code.ok()?;
            if out.is_null() {
                return Err(Error::from_hresult(E_POINTER));
            }
            Ok(IUnknown::from_raw(out))
        }
    }

    unsafe fn declared(screen: &IUnknown) -> Option<bool> {
        unsafe {
            let monitor = object(screen, slot::MONITOR).ok()??;
            let mut second = null_mut();
            if monitor.query(&MONITOR_2, &mut second).is_err() || second.is_null() {
                return None;
            }
            let second = IUnknown::from_raw(second);
            value::<u8>(&second, slot::DOLBY_VISION).ok().map(|said| said != 0)
        }
    }

    pub(super) fn screens(target: Option<Target>, monitor: bool) -> Result<Vec<(bool, Sink)>> {
        type Create = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT;
        unsafe {
            let statics = statics()?;
            let mut manager = null_mut();
            function::<Create>(&statics, slot::CREATE)(statics.as_raw(), 0, &mut manager).ok()?;
            if manager.is_null() {
                return Err(Error::from_hresult(E_POINTER));
            }
            let manager = IUnknown::from_raw(manager);
            let state = needed(&needed(&manager, slot::READ_STATE)?, slot::STATE)?;
            let mut all = Vec::new();
            for view in members(&needed(&state, slot::VIEWS)?)? {
                for path in members(&needed(&view, slot::PATHS)?)? {
                    let screen = needed(&path, slot::TARGET)?;
                    let own = target.is_some_and(|(card, output)| {
                        value::<u32>(&screen, slot::RELATIVE_ID).ok() == Some(output)
                            && object(&screen, slot::ADAPTER)
                                .ok()
                                .flatten()
                                .and_then(|adapter| value::<Card>(&adapter, slot::ADAPTER_ID).ok())
                                .is_some_and(|id| id.low == card.LowPart && id.high == card.HighPart)
                    });
                    let format = needed(&path, slot::WIRE_FORMAT)?;
                    let wire = Wire::of(value(&format, slot::EOTF)?, value(&format, slot::HDR_METADATA)?);
                    let declared = if monitor { declared(&screen) } else { None };
                    all.push((own, Sink { declared, wire }));
                }
            }
            Ok(all)
        }
    }
}

fn chosen(all: &[(bool, Sink)]) -> Sink {
    match (all.iter().find(|s| s.0), all) {
        (Some(own), _) => own.1,
        (None, [only]) => only.1,
        _ => Sink::UNKNOWN,
    }
}

fn asked_of_windows(name: Option<String>) -> Sink {
    let (send, receive) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("coroq-dolby-screen".into()).spawn(move || {
        let _ = send.send(read(name.as_deref().and_then(target_of)));
    });
    if spawned.is_err() {
        return Sink::UNKNOWN;
    }
    match receive.recv_timeout(ASK_FOR_AT_MOST) {
        Ok(Ok(all)) => chosen(&all),
        Ok(Err(error)) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                tracing::warn!(error = %error.message(), "Dolby Vision: Windows does not describe its screens (said once)");
            }
            Sink::UNKNOWN
        }
        Err(_) => Sink::UNKNOWN,
    }
}

fn screen_name() -> Option<String> {
    if let Some(screen) = super::decision().and_then(|d| d.screen.as_ref()) {
        return Some(screen.name.clone());
    }
    let all = super::screens();
    super::own_screen(&all).map(|i| all[i].name.clone())
}

static LAST: Mutex<Option<(Instant, Sink)>> = Mutex::new(None);
static ASKING: AtomicBool = AtomicBool::new(false);

fn cached() -> Option<(Instant, Sink)> {
    *LAST.lock().unwrap_or_else(|e| e.into_inner())
}

fn known() -> Sink {
    cached().map_or(Sink::UNKNOWN, |(_, sink)| sink)
}

fn refresh() -> Sink {
    if ASKING.swap(true, Ordering::AcqRel) {
        return known();
    }
    let sink = asked_of_windows(screen_name());
    ASKING.store(false, Ordering::Release);
    let before = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let before = last.map(|(_, s)| s);
        *last = Some((Instant::now(), sink));
        before
    };
    if let Some(before) = before
        && before.wire != sink.wire
        && sink.wire != Wire::Unknown
    {
        tracing::info!(
            before = before.wire.word(),
            now = sink.wire.word(),
            engaged = engaged(),
            "Dolby Vision: what Windows sends the game's screen changed"
        );
    }
    sink
}

pub fn sink() -> Sink {
    match cached() {
        Some((at, sink)) if at.elapsed() < FRESH_FOR => sink,
        _ => refresh(),
    }
}

fn warm() {
    if ASKING.load(Ordering::Acquire) {
        return;
    }
    let spawned = std::thread::Builder::new().name("coroq-dolby-warm".into()).spawn(|| {
        let sink = refresh();
        tracing::info!(
            declared = ?sink.declared,
            wire = sink.wire.word(),
            "Dolby Vision: what Windows sends the game's screen before the first picture"
        );
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "Dolby Vision: no thread to ask Windows about the game's screen");
    }
}

pub fn start() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let mode = asked();
    tracing::info!(
        mode = mode.word(),
        forced = forced().is_some(),
        hold = hold_asked(),
        hdr10_metadata_kept = metadata_kept(),
        "Dolby Vision: asked ({SWITCH}, {HOLD_SWITCH})"
    );
    if mode != Mode::Off && super::asked() != Mode::Off {
        warm();
    }
}

const UNDECIDED: u8 = 0;
const NOT_ENGAGED: u8 = 1;
const ENGAGED: u8 = 2;

static RUN: AtomicU8 = AtomicU8::new(UNDECIDED);

pub(super) fn engage() -> bool {
    match RUN.load(Ordering::Relaxed) {
        NOT_ENGAGED => return false,
        ENGAGED => return true,
        _ => {}
    }
    let mode = asked();
    let sink = if mode == Mode::Off { Sink::UNKNOWN } else { known() };
    let on = engages(mode, sink);
    RUN.store(if on { ENGAGED } else { NOT_ENGAGED }, Ordering::Relaxed);
    let hold = on && hold_asked();
    tracing::info!(
        mode = mode.word(),
        forced = forced().is_some(),
        declared = ?sink.declared,
        wire = sink.wire.word(),
        engaged = on,
        hdr10_metadata = !on || metadata_kept(),
        hold,
        "Dolby Vision: decided for this run (Windows does the Dolby processing of an HDR picture with \"Use Dolby \
         Vision mode\" on; engaged, the title's HDR10 static metadata stays off the swap chain: {METADATA_SWITCH}=1 \
         keeps it, {SWITCH}=off leaves all of this out)"
    );
    if !on && mode == Mode::Auto && sink.declared == Some(true) {
        tracing::info!(
            wire = sink.wire.word(),
            "Dolby Vision: the game's screen declares it in its HDR mode and Windows does not send it now: with \"Use \
             Dolby Vision mode\" on in Windows (Settings > System > Display > HDR), a run presents by its rules"
        );
    }
    if mode != Mode::Off && sink.wire == Wire::Unknown {
        warm();
    }
    if hold {
        hold::start();
    }
    on
}

pub fn engaged() -> bool {
    RUN.load(Ordering::Relaxed) == ENGAGED
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub mode: Mode,
    pub hold: bool,
    pub declared: Option<bool>,
    pub wire: Wire,
    pub engaged: bool,
    pub hdr: bool,
    pub held: bool,
}

pub fn report() -> Report {
    let mode = asked();
    let hdr = super::on();
    let sink = if mode != Mode::Off && hdr { sink() } else { known() };
    Report {
        mode,
        hold: hold_asked(),
        declared: sink.declared,
        wire: sink.wire,
        engaged: engaged(),
        hdr,
        held: hold::running(),
    }
}

mod hold {
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_TOPMOST, LWA_ALPHA, MSG, RegisterClassExW,
        SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetTimer, SetWindowPos, WM_TIMER, WNDCLASSEXW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::{PCWSTR, w};

    const CLASS: PCWSTR = w!("CoroqDolbyVisionHold");
    const EVERY_MS: u32 = 2000;

    static STARTED: AtomicBool = AtomicBool::new(false);
    static RUNNING: AtomicBool = AtomicBool::new(false);

    pub(super) fn running() -> bool {
        RUNNING.load(Ordering::Relaxed)
    }

    pub(super) fn start() {
        if STARTED.swap(true, Ordering::Relaxed) {
            return;
        }
        if let Err(error) = std::thread::Builder::new().name("coroq-dolby-hold".into()).spawn(run) {
            tracing::warn!(%error, "Dolby Vision: the hold window's thread could not start");
        }
    }

    fn corner() -> (i32, i32) {
        let window = crate::presentation::window::game().or_else(crate::host::shown_window);
        let monitor = unsafe {
            match window {
                Some(hwnd) => MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                None => MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY),
            }
        };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            (info.rcMonitor.left, info.rcMonitor.top)
        } else {
            (0, 0)
        }
    }

    fn place(hwnd: HWND) {
        let (x, y) = corner();
        let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, 1, 1, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    unsafe extern "system" fn procedure(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == WM_TIMER {
            place(hwnd);
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(hwnd, message, w, l) }
    }

    pub(super) fn make() -> windows::core::Result<HWND> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA)?;
            place(hwnd);
            Ok(hwnd)
        }
    }

    fn run() {
        let hwnd = match make() {
            Ok(hwnd) => hwnd,
            Err(error) => {
                tracing::warn!(error = %error.message(), "Dolby Vision: the hold window could not be made");
                return;
            }
        };
        unsafe {
            SetTimer(Some(hwnd), 1, EVERY_MS, None);
            RUNNING.store(true, Ordering::Relaxed);
            tracing::info!(
                "Dolby Vision: a one-pixel window stays over the game's screen so that Windows keeps composing it \
                 ({}=0 leaves it out)",
                super::HOLD_SWITCH
            );
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                DispatchMessageW(&message);
            }
        }
        RUNNING.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_is_read_from_its_two_words() {
        assert_eq!(Wire::of(0, 0), Wire::Sdr);
        assert_eq!(Wire::of(1, 0), Wire::Hdr10);
        assert_eq!(Wire::of(1, 1), Wire::Hdr10);
        assert_eq!(Wire::of(1, 2), Wire::Hdr10Plus);
        assert_eq!(Wire::of(1, 3), Wire::DolbyVision);
        assert_eq!(Wire::of(0, 3), Wire::DolbyVision);
        assert_eq!(Wire::of(7, 0), Wire::Unknown);
        let words: Vec<_> =
            [Wire::Unknown, Wire::Sdr, Wire::Hdr10, Wire::Hdr10Plus, Wire::DolbyVision].map(Wire::word).into();
        assert_eq!(words, ["unknown", "sdr", "hdr10", "hdr10plus", "dolby_vision"]);
    }

    #[test]
    fn auto_engages_only_when_windows_sends_dolby_vision() {
        let sink = |declared, wire| Sink { declared, wire };
        for wire in [Wire::Unknown, Wire::Sdr, Wire::Hdr10, Wire::Hdr10Plus, Wire::DolbyVision] {
            for declared in [None, Some(false), Some(true)] {
                assert!(!engages(Mode::Off, sink(declared, wire)));
                assert!(engages(Mode::On, sink(declared, wire)));
                assert_eq!(engages(Mode::Auto, sink(declared, wire)), wire == Wire::DolbyVision);
            }
        }
        assert!(!engages(Mode::Auto, Sink::UNKNOWN));
        assert_eq!(DEFAULT_MODE, Mode::Auto);
    }

    #[test]
    fn the_game_s_screen_is_the_one_marked_or_the_only_one() {
        let dolby = Sink { declared: Some(true), wire: Wire::DolbyVision };
        let plain = Sink { declared: Some(false), wire: Wire::Sdr };
        assert_eq!(chosen(&[]), Sink::UNKNOWN);
        assert_eq!(chosen(&[(false, dolby)]), dolby);
        assert_eq!(chosen(&[(false, plain), (true, dolby)]), dolby);
        assert_eq!(chosen(&[(false, plain), (false, dolby)]), Sink::UNKNOWN);
    }

    #[test]
    fn the_switches_take_their_words() {
        assert_eq!(flag(Some("1")), Some(true));
        assert_eq!(flag(Some(" On ")), Some(true));
        assert_eq!(flag(Some(" 0 ")), Some(false));
        assert_eq!(flag(Some("off")), Some(false));
        assert_eq!(flag(Some("yes")), None);
        assert_eq!(flag(None), None);
        assert_eq!(mode_of(Some("auto")), Some(Mode::Auto));
        assert_eq!(mode_of(Some(" on ")), Some(Mode::On));
        assert_eq!(mode_of(Some("0")), Some(Mode::Off));
        assert_eq!(mode_of(Some("lldv")), None);
        assert_eq!(mode_of(None), None);
    }

    #[test]
    fn the_monitor_is_asked_from_windows_11_on() {
        assert!(!asks_the_monitor(None, 19045));
        assert!(!asks_the_monitor(Some("auto"), 19045));
        assert!(asks_the_monitor(None, WINDOWS_11));
        assert!(asks_the_monitor(Some("1"), 19045));
        assert!(!asks_the_monitor(Some("0"), 26100));
    }

    #[test]
    #[ignore = "asks the Windows of this machine about its screens"]
    fn what_windows_sends_a_screen_is_read_without_its_monitor() {
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::core::w;
        if !is_the_child() {
            let name = "what_windows_sends_a_screen_is_read_without_its_monitor";
            return in_a_process_of_its_own(module_path!(), name, false);
        }
        let loaded = || unsafe { GetModuleHandleW(w!("Windows.Graphics.dll")) }.is_ok();
        assert!(!loaded(), "loaded before anything was asked");
        let without = runtime::screens(None, false).expect("the Windows Runtime's description of the screens");
        assert!(!without.is_empty() && without.iter().all(|s| s.1.declared.is_none()), "{without:?}");
        assert!(!loaded(), "the monitor was asked: {without:?}");
        let with = runtime::screens(None, true).expect("the Windows Runtime's description of the screens");
        println!("without the monitor: {without:?}; with it: {with:?}");
        assert!(loaded(), "the monitor is described by another library here");
        assert!(without.iter().zip(&with).all(|(a, b)| a.1.wire == b.1.wire));
    }

    #[test]
    #[ignore = "asks the Windows of this machine about its screens"]
    fn windows_describes_its_screens() {
        let screens = crate::presentation::hdr::screens();
        assert!(!screens.is_empty(), "no screen");
        for screen in &screens {
            let target = target_of(&screen.name);
            let all = read(target).expect("the Windows Runtime's description of the screens");
            println!(
                "{}: HDR {}, {:?}; its output {:?}; Windows drives {} screen(s): {:?}; taken as the game's: {:?}",
                screen.name,
                screen.hdr,
                screen.luminance,
                target.map(|(card, output)| (card.HighPart, card.LowPart, output)),
                all.len(),
                all,
                chosen(&all)
            );
            assert!(target.is_some(), "{}: no output found for it", screen.name);
            assert!(all.iter().any(|s| s.0), "{}: none of Windows' screens is its output", screen.name);
        }
        println!("asked on its own thread: {:?}", asked_of_windows(screens.first().map(|s| s.name.clone())));
    }

    #[test]
    #[ignore = "makes a window on this machine's screen"]
    fn the_hold_window_is_one_pixel() {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{
            DestroyWindow, GWL_EXSTYLE, GetWindowLongW, GetWindowRect, WS_EX_LAYERED, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        };
        let hwnd = hold::make().expect("the window");
        let mut rect = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut rect) }.expect("its place");
        assert_eq!((rect.right - rect.left, rect.bottom - rect.top), (1, 1));
        let style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        for wanted in [WS_EX_LAYERED, WS_EX_TOPMOST, WS_EX_TRANSPARENT] {
            assert_eq!(style & wanted.0, wanted.0, "{wanted:?}");
        }
        unsafe { DestroyWindow(hwnd) }.expect("gone");
    }
}
