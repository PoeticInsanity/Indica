// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static ROUTE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

fn requested(value: Option<&str>) -> bool {
    !matches!(
        value.map(str::trim).map(str::to_ascii_lowercase).as_deref(),
        Some("0" | "off" | "false" | "no")
    )
}

const RECLAIM_MOST: u32 = 3;
const HEALTHY_TO_FORGET: u32 = 2;
#[cfg(windows)]
const RECLAIM_TIMER: usize = 0x5243;
#[cfg(windows)]
const RECLAIM_EVERY_MS: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Ours,
    Game,
    Window(usize),
    Untargeted,
    Unregistered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Keep,
    Wait,
    Reclaim,
    Leave,
}

#[derive(Debug, Default)]
struct Reclaim {
    streak: u32,
    healthy: u32,
    parked: usize,
    paused: bool,
}

impl Reclaim {
    fn next(&mut self, owner: Owner, game_known: bool, focused: bool, alive: impl Fn(usize) -> bool) -> Step {
        if owner == Owner::Ours {
            self.parked = 0;
            self.healthy += 1;
            if self.healthy >= HEALTHY_TO_FORGET {
                self.streak = 0;
            }
            return Step::Keep;
        }
        self.healthy = 0;
        if !game_known || owner == Owner::Untargeted {
            return Step::Leave;
        }
        if let Owner::Window(window) = owner
            && alive(window)
        {
            self.parked = window;
            return Step::Wait;
        }
        let parked_alive = self.parked != 0 && alive(self.parked);
        if owner == Owner::Unregistered && self.parked == 0 {
            return Step::Leave;
        }
        if (parked_alive && owner != Owner::Unregistered) || !focused {
            return Step::Wait;
        }
        if self.streak >= RECLAIM_MOST {
            return Step::Leave;
        }
        self.streak += 1;
        self.parked = 0;
        Step::Reclaim
    }
}

fn reclaim_on(value: Option<&str>) -> bool {
    requested(value)
}

#[cfg(windows)]
thread_local! {
    static RECLAIM: std::cell::RefCell<Reclaim> = std::cell::RefCell::new(Reclaim::default());
}

#[cfg(windows)]
fn owner_of(ours: usize, game: usize) -> Owner {
    use windows_sys::Win32::UI::Input::{GetRegisteredRawInputDevices, RAWINPUTDEVICE};
    let empty = RAWINPUTDEVICE { usUsagePage: 0, usUsage: 0, dwFlags: 0, hwndTarget: std::ptr::null_mut() };
    let mut list = [empty; 32];
    let mut room = list.len() as u32;
    let count =
        unsafe { GetRegisteredRawInputDevices(list.as_mut_ptr(), &mut room, size_of::<RAWINPUTDEVICE>() as u32) };
    let Some(now) = list.get(..count as usize) else { return Owner::Ours };
    match now.iter().find(|d| d.usUsagePage == 0x01 && d.usUsage == 0x02).map(|d| d.hwndTarget as usize) {
        None => Owner::Unregistered,
        Some(0) => Owner::Untargeted,
        Some(window) if window == ours => Owner::Ours,
        Some(window) if window == game => Owner::Game,
        Some(window) => Owner::Window(window),
    }
}

#[cfg(windows)]
fn class_of(window: usize) -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;
    if window == 0 {
        return String::new();
    }
    let mut name = [0u16; 128];
    let len = unsafe { GetClassNameW(window as _, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..len.max(0) as usize])
}

#[cfg(windows)]
fn owner_tick(ours: *mut std::ffi::c_void) {
    use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices};
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, PostQuitMessage};
    let game = super::host::game() as usize;
    let owner = owner_of(ours as usize, game);
    let focused = super::host::focused();
    RECLAIM.with_borrow_mut(|state| {
        let step = state.next(owner, game != 0, focused, |window| unsafe { IsWindow(window as _) } != 0);
        let window = match owner {
            Owner::Game => game,
            Owner::Window(window) => window,
            _ => 0,
        };
        match step {
            Step::Keep if state.paused => {
                let _route = ROUTE.lock().unwrap_or_else(|error| error.into_inner());
                ACTIVE.store(true, Ordering::Release);
                super::RAW_WINDOW.store(0, Ordering::Relaxed);
                state.paused = false;
                tracing::info!("mouse: the dedicated raw-input thread has the mouse again");
            }
            Step::Keep => {}
            Step::Wait if !state.paused => {
                let _route = ROUTE.lock().unwrap_or_else(|error| error.into_inner());
                ACTIVE.store(false, Ordering::Release);
                state.paused = true;
                tracing::info!(
                    window = format_args!("{window:#x}"),
                    class = class_of(window),
                    focused,
                    "mouse: another window took the raw mouse input; the game window reads it until it can be taken back (COROQ_MOUSE_RAW_RECLAIM)"
                );
            }
            Step::Wait => {}
            Step::Reclaim => {
                let device = RAWINPUTDEVICE {
                    usUsagePage: 0x01,
                    usUsage: 0x02,
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: ours,
                };
                let _route = ROUTE.lock().unwrap_or_else(|error| error.into_inner());
                if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
                    drop(_route);
                    leave(state, window, "the registration was refused");
                    unsafe { PostQuitMessage(0) };
                    return;
                }
                ACTIVE.store(true, Ordering::Release);
                super::RAW_WINDOW.store(0, Ordering::Relaxed);
                state.paused = false;
                tracing::info!(
                    window = format_args!("{window:#x}"),
                    class = class_of(window),
                    attempt = state.streak,
                    "mouse: raw mouse input taken back for the dedicated thread"
                );
            }
            Step::Leave => {
                leave(state, window, "another component keeps the mouse");
                unsafe { PostQuitMessage(0) };
            }
        }
    });
}

#[cfg(windows)]
fn leave(state: &mut Reclaim, window: usize, why: &str) {
    let _route = ROUTE.lock().unwrap_or_else(|error| error.into_inner());
    ACTIVE.store(false, Ordering::Release);
    state.paused = true;
    tracing::warn!(
        why,
        window = format_args!("{window:#x}"),
        class = class_of(window),
        streak = state.streak,
        "mouse: the dedicated raw-input thread stops; the game window reads the mouse"
    );
}

#[cfg(windows)]
pub(super) fn route_lock() -> std::sync::MutexGuard<'static, ()> {
    ROUTE.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(windows)]
pub(super) fn register_fallback(hwnd: *mut std::ffi::c_void) {
    let _route = ROUTE.lock().unwrap_or_else(|error| error.into_inner());
    if active()
        || super::RAW_WINDOW.load(Ordering::Relaxed) == hwnd as usize
        || !super::host::focused()
    {
        return;
    }
    super::RAW_WINDOW.store(hwnd as usize, Ordering::Relaxed);
    super::host::register_raw(hwnd);
}

#[cfg(windows)]
struct RawThread {
    id: u32,
    hwnd: usize,
    handle: std::thread::JoinHandle<()>,
}

#[cfg(windows)]
unsafe extern "system" fn window_proc(
    hwnd: *mut std::ffi::c_void,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_INPUT, WM_TIMER};
    if message == WM_TIMER && wparam == RECLAIM_TIMER {
        owner_tick(hwnd);
        return 0;
    }
    if message == WM_INPUT
        && super::captured()
        && let Some((dx, dy)) = super::host::raw_motion(lparam)
    {
        super::add_motion(dx, dy);
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

#[cfg(windows)]
fn run(sender: std::sync::mpsc::SyncSender<Result<(u32, usize), String>>) {
    use windows_sys::Win32::Foundation::ERROR_CLASS_ALREADY_EXISTS;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
    };
    use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
        RegisterClassExW, SetTimer, WNDCLASSEXW,
    };

    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    let class_name: Vec<u16> = "CoroqRawMouseInput\0".encode_utf16().collect();
    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    if unsafe { RegisterClassExW(&class) } == 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_CLASS_ALREADY_EXISTS as i32) {
            let _ = sender.send(Err(format!("RegisterClassExW: {error}")));
            return;
        }
    }
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        let _ = sender.send(Err(format!(
            "CreateWindowExW: {}",
            std::io::Error::last_os_error()
        )));
        return;
    }
    let device = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x02,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    };
    let _route = ROUTE.lock().unwrap_or_else(|error| error.into_inner());
    if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
        let _ = sender.send(Err(format!(
            "RegisterRawInputDevices: {}",
            std::io::Error::last_os_error()
        )));
        unsafe { DestroyWindow(hwnd) };
        return;
    }
    ACTIVE.store(true, Ordering::Release);
    super::RAW_WINDOW.store(0, Ordering::Relaxed);
    drop(_route);
    let watched = reclaim_on(std::env::var("COROQ_MOUSE_RAW_RECLAIM").ok().as_deref())
        && unsafe { SetTimer(hwnd, RECLAIM_TIMER, RECLAIM_EVERY_MS, None) } != 0;
    tracing::info!(
        watched,
        "mouse: the raw-input registration is checked each second and taken back after an overlay took it \
         (COROQ_MOUSE_RAW_RECLAIM=0: never checked)"
    );
    let _ = sender.send(Ok((unsafe { GetCurrentThreadId() }, hwnd as usize)));
    if super::lean::on() {
        pump_batched();
    } else {
        let mut message: MSG = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
            unsafe { DispatchMessageW(&message) };
        }
    }
    let _route = ROUTE.lock().unwrap_or_else(|error| error.into_inner());
    ACTIVE.store(false, Ordering::Release);
    super::RAW_WINDOW.store(0, Ordering::Relaxed);
    drop(_route);
    unsafe { DestroyWindow(hwnd) };
}

#[cfg(windows)]
fn pump_batched() {
    use windows_sys::Win32::Foundation::WAIT_FAILED;
    use windows_sys::Win32::System::Threading::INFINITE;
    use windows_sys::Win32::UI::Input::{GetRawInputBuffer, RAWINPUTHEADER};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
        PeekMessageW, QS_POSTMESSAGE, QS_RAWINPUT, QS_SENDMESSAGE, QS_TIMER, WM_QUIT,
    };

    let mut room = vec![0u64; 8192];
    let room_bytes = size_of_val(room.as_slice());
    loop {
        let waited = unsafe {
            MsgWaitForMultipleObjectsEx(
                0,
                std::ptr::null(),
                INFINITE,
                QS_RAWINPUT | QS_POSTMESSAGE | QS_SENDMESSAGE | QS_TIMER,
                MWMO_INPUTAVAILABLE,
            )
        };
        if waited == WAIT_FAILED {
            std::thread::sleep(super::lean::PACE);
        }
        let woke = std::time::Instant::now();
        let mut batch = super::lean::Batch::default();
        loop {
            let mut size = room_bytes as u32;
            let count = unsafe {
                GetRawInputBuffer(
                    room.as_mut_ptr().cast(),
                    &mut size,
                    size_of::<RAWINPUTHEADER>() as u32,
                )
            };
            if count == 0 || count == u32::MAX {
                break;
            }
            let bytes =
                unsafe { std::slice::from_raw_parts(room.as_ptr().cast::<u8>(), room_bytes) };
            batch.read(bytes, count);
        }
        if batch.reports > 0 && super::captured() {
            super::add_travel(batch.motion, batch.travel);
        }
        let mut message: MSG = unsafe { std::mem::zeroed() };
        while unsafe { PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if message.message == WM_QUIT {
                return;
            }
            unsafe { DispatchMessageW(&message) };
        }
        let handed = std::time::Instant::now();
        if let Some(rest) = super::lean::rest_after(woke, handed, batch.reports) {
            std::thread::sleep(rest);
        }
    }
}

#[cfg(windows)]
fn spawn() -> Result<RawThread, String> {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let handle = std::thread::Builder::new()
        .name("coroq-raw-mouse".into())
        .spawn(move || run(sender))
        .map_err(|error| error.to_string())?;
    match receiver.recv() {
        Ok(Ok((id, hwnd))) => Ok(RawThread { id, hwnd, handle }),
        Ok(Err(error)) => {
            let _ = handle.join();
            Err(error)
        }
        Err(error) => {
            let _ = handle.join();
            Err(format!("raw-input thread startup: {error}"))
        }
    }
}

#[cfg(windows)]
pub(super) fn start() {
    static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if !requested(std::env::var("COROQ_MOUSE_RAW_THREAD").ok().as_deref()) {
        tracing::info!("mouse: raw input stays on the guest window (COROQ_MOUSE_RAW_THREAD=0)");
        return;
    }
    STARTED.get_or_init(|| match spawn() {
        Ok(thread) => {
            tracing::info!(
                thread_id = thread.id,
                window = format_args!("{:#x}", thread.hwnd),
                "mouse: dedicated raw-input thread active"
            );
            drop(thread.handle);
        }
        Err(error) => {
            tracing::warn!(
                error,
                "mouse: dedicated raw input unavailable; the guest window receives it"
            );
        }
    });
}

#[cfg(not(windows))]
pub(super) fn start() {}

#[cfg(test)]
mod reclaim_tests {
    use super::*;

    #[test]
    fn a_game_window_redirect_is_taken_back_once_focused_and_within_bounds() {
        let mut r = Reclaim::default();
        let none = |_: usize| false;
        assert_eq!(r.next(Owner::Ours, true, true, none), Step::Keep);
        assert_eq!(r.next(Owner::Game, true, false, none), Step::Wait);
        assert_eq!(r.next(Owner::Game, true, true, none), Step::Reclaim);
        assert_eq!(r.next(Owner::Game, true, true, none), Step::Reclaim);
        assert_eq!(r.next(Owner::Game, true, true, none), Step::Reclaim);
        assert_eq!(r.next(Owner::Game, true, true, none), Step::Leave);
        let mut r = Reclaim::default();
        for _ in 0..3 {
            assert_eq!(r.next(Owner::Game, true, true, none), Step::Reclaim);
            assert_eq!(r.next(Owner::Ours, true, true, none), Step::Keep);
            assert_eq!(r.next(Owner::Ours, true, true, none), Step::Keep);
        }
        assert_eq!(r.next(Owner::Game, true, true, none), Step::Reclaim);
    }

    #[test]
    fn a_live_foreign_window_is_left_alone_until_it_is_gone() {
        let mut r = Reclaim::default();
        let live = std::cell::Cell::new(true);
        let alive = |w: usize| w == 0x40 && live.get();
        assert_eq!(r.next(Owner::Window(0x40), true, true, alive), Step::Wait);
        assert_eq!(r.next(Owner::Game, true, true, alive), Step::Wait);
        assert_eq!(r.next(Owner::Unregistered, true, true, alive), Step::Reclaim);
        let mut r = Reclaim::default();
        assert_eq!(r.next(Owner::Window(0x40), true, true, alive), Step::Wait);
        live.set(false);
        assert_eq!(r.next(Owner::Window(0x40), true, false, alive), Step::Wait);
        assert_eq!(r.next(Owner::Window(0x40), true, true, alive), Step::Reclaim);
        let mut r = Reclaim::default();
        live.set(true);
        assert_eq!(r.next(Owner::Window(0x40), true, true, alive), Step::Wait);
        live.set(false);
        assert_eq!(r.next(Owner::Unregistered, true, true, alive), Step::Reclaim);
    }

    #[test]
    fn an_overlay_that_keeps_its_window_open_gives_the_mouse_back_each_time() {
        let mut r = Reclaim::default();
        let alive = |w: usize| w == 0x40;
        for _ in 0..5 {
            assert_eq!(r.next(Owner::Window(0x40), true, true, alive), Step::Wait);
            assert_eq!(r.next(Owner::Unregistered, true, false, alive), Step::Wait);
            assert_eq!(r.next(Owner::Unregistered, true, true, alive), Step::Reclaim);
            assert_eq!(r.next(Owner::Ours, true, true, alive), Step::Keep);
            assert_eq!(r.next(Owner::Ours, true, true, alive), Step::Keep);
        }
        for _ in 0..3 {
            assert_eq!(r.next(Owner::Window(0x40), true, true, alive), Step::Wait);
            assert_eq!(r.next(Owner::Unregistered, true, true, alive), Step::Reclaim);
        }
        assert_eq!(r.next(Owner::Window(0x40), true, true, alive), Step::Wait);
        assert_eq!(r.next(Owner::Unregistered, true, true, alive), Step::Leave);
    }

    #[test]
    fn a_lasting_handover_is_left_to_its_owner() {
        let none = |_: usize| false;
        assert_eq!(Reclaim::default().next(Owner::Unregistered, true, true, none), Step::Leave);
        assert_eq!(Reclaim::default().next(Owner::Untargeted, true, true, none), Step::Leave);
        assert_eq!(Reclaim::default().next(Owner::Game, false, true, none), Step::Leave);
        assert_eq!(Reclaim::default().next(Owner::Ours, false, true, none), Step::Keep);
        assert!(reclaim_on(None) && !reclaim_on(Some("0")) && !reclaim_on(Some(" Off ")));
    }
}
