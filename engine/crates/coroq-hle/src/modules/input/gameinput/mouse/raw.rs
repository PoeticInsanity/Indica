// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(windows)]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static ROUTE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

fn requested(value: Option<&str>) -> bool {
    !matches!(
        value.map(str::trim).map(str::to_ascii_lowercase).as_deref(),
        Some("0" | "off" | "false" | "no")
    )
}

const QUICK_TRIES: u32 = 3;
const RESTS: [u32; 5] = [1, 5, 10, 20, 30];
const HEALTHY_TO_FORGET: u32 = 2;
const KEPT_TO_FORGET: u32 = 60;
#[cfg(windows)]
const RECLAIM_TIMER: usize = 0x5243;
#[cfg(windows)]
const RECLAIM_EVERY_MS: u32 = 1000;
#[cfg(windows)]
const SAID_MOST: u32 = 40;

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
}

#[derive(Debug, Default)]
struct Reclaim {
    tries: u32,
    kept: u32,
    waited: u32,
    healthy: u32,
}

impl Reclaim {
    fn next(&mut self, owner: Owner, focused: bool, alive: impl Fn(usize) -> bool) -> Step {
        if owner == Owner::Ours {
            self.waited = 0;
            self.healthy = self.healthy.saturating_add(1);
            if self.healthy >= HEALTHY_TO_FORGET {
                self.tries = 0;
            }
            if self.healthy >= KEPT_TO_FORGET {
                self.kept = 0;
            }
            return Step::Keep;
        }
        if !focused {
            *self = Self::default();
            return Step::Wait;
        }
        self.healthy = 0;
        self.waited += 1;
        let slower = self.tries.saturating_sub(QUICK_TRIES - 1) as usize;
        let (kept, rest) = match owner {
            Owner::Window(window) if alive(window) => (true, self.kept as usize),
            Owner::Game | Owner::Untargeted => (false, slower),
            _ => {
                self.kept = 0;
                (false, slower.min(1))
            }
        };
        if self.waited < RESTS[rest.min(RESTS.len() - 1)] {
            return Step::Wait;
        }
        self.waited = 0;
        if kept {
            self.kept += 1;
        } else {
            self.tries += 1;
        }
        Step::Reclaim
    }
}

#[cfg(windows)]
fn reclaim_on() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let on = requested(std::env::var("COROQ_MOUSE_RAW_RECLAIM").ok().as_deref());
        tracing::info!(
            on,
            "mouse: the raw-input registration is checked each second and taken back after an overlay took it, less and \
             less often from a program that keeps it (COROQ_MOUSE_RAW_RECLAIM=0: never checked)"
        );
        on
    });
    *ON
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
fn register(target: usize, flags: u32) -> bool {
    use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RegisterRawInputDevices};
    let device = RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x02, dwFlags: flags, hwndTarget: target as _ };
    unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
}

#[cfg(windows)]
#[derive(Debug, Default)]
struct Watch {
    reclaim: Reclaim,
    lost: bool,
    said: u32,
}

#[cfg(windows)]
static WATCH: std::sync::LazyLock<std::sync::Mutex<Watch>> = std::sync::LazyLock::new(Default::default);

#[cfg(windows)]
impl Watch {
    fn say(&mut self) -> bool {
        self.said = self.said.saturating_add(1);
        self.said <= SAID_MOST
    }

    fn check(&mut self, ours: usize, flags: u32, game: usize, focused: bool) {
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
        let owner = owner_of(ours, game);
        let step = self.reclaim.next(owner, focused, |window| unsafe { IsWindow(window as _) } != 0);
        let class = || match owner {
            Owner::Game => class_of(game),
            Owner::Window(window) => class_of(window),
            _ => String::new(),
        };
        let lost = std::mem::replace(&mut self.lost, step == Step::Wait);
        match step {
            Step::Keep if lost && self.say() => {
                tracing::info!("mouse: the raw mouse input came back by itself");
            }
            Step::Wait if !lost && self.say() => {
                tracing::info!(
                    ?owner,
                    class = class(),
                    focused,
                    "mouse: another program has the raw mouse input; the game asks for it again while it is in front"
                );
            }
            Step::Reclaim => {
                let taken = register(ours, flags);
                let error = std::io::Error::last_os_error();
                if self.say() {
                    let (tries, kept) = (self.reclaim.tries, self.reclaim.kept);
                    if taken {
                        tracing::info!(?owner, class = class(), tries, kept, "mouse: raw mouse input taken back");
                    } else {
                        tracing::warn!(?owner, class = class(), tries, kept, %error, "mouse: raw mouse input refused");
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(windows)]
fn check(ours: *mut std::ffi::c_void, flags: u32) {
    let focused = super::ENABLED_NOW.load(Ordering::Relaxed) && super::host::focused();
    let mut watch = WATCH.lock().unwrap_or_else(|error| error.into_inner());
    watch.check(ours as usize, flags, super::host::game() as usize, focused);
}

#[cfg(windows)]
pub(super) fn route_lock() -> std::sync::MutexGuard<'static, ()> {
    ROUTE.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(windows)]
pub(super) fn register_fallback(hwnd: *mut std::ffi::c_void) {
    let _route = route_lock();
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
pub(super) fn keep_fallback() {
    static NEXT_US: AtomicU64 = AtomicU64::new(0);
    let now = super::now_us();
    if active() || now < NEXT_US.load(Ordering::Relaxed) || !reclaim_on() {
        return;
    }
    NEXT_US.store(now + u64::from(RECLAIM_EVERY_MS) * 1000, Ordering::Relaxed);
    let _route = route_lock();
    let game = super::host::game();
    if !active() && !game.is_null() && super::RAW_WINDOW.load(Ordering::Relaxed) == game as usize {
        check(game, 0);
    }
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
    use windows_sys::Win32::UI::Input::RIDEV_INPUTSINK;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_INPUT, WM_TIMER};
    if message == WM_TIMER && wparam == RECLAIM_TIMER {
        let _route = route_lock();
        check(hwnd, RIDEV_INPUTSINK);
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
    use windows_sys::Win32::UI::Input::RIDEV_INPUTSINK;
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
    let _route = route_lock();
    if !register(hwnd as usize, RIDEV_INPUTSINK) {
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
    if reclaim_on() && unsafe { SetTimer(hwnd, RECLAIM_TIMER, RECLAIM_EVERY_MS, None) } == 0 {
        tracing::warn!(
            error = %std::io::Error::last_os_error(),
            "mouse: no timer to check the raw-input registration"
        );
    }
    let _ = sender.send(Ok((unsafe { GetCurrentThreadId() }, hwnd as usize)));
    if super::lean::on() {
        pump_batched();
    } else {
        let mut message: MSG = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
            unsafe { DispatchMessageW(&message) };
        }
    }
    let _route = route_lock();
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

    const OVERLAY: usize = 0x40;

    fn taken(r: &mut Reclaim, seconds: u32, owner: Owner, alive: bool) -> Vec<u32> {
        (1..=seconds).filter(|_| r.next(owner, true, |w| alive && w == OVERLAY) == Step::Reclaim).collect()
    }

    fn healthy(r: &mut Reclaim, seconds: u32) {
        for _ in 0..seconds {
            assert_eq!(r.next(Owner::Ours, true, |_| true), Step::Keep);
        }
    }

    #[test]
    fn an_overlay_gone_before_it_was_seen_gives_the_mouse_back_each_time() {
        let mut r = Reclaim::default();
        for _ in 0..10 {
            healthy(&mut r, HEALTHY_TO_FORGET);
            assert_eq!(r.next(Owner::Unregistered, false, |_| true), Step::Wait);
            assert_eq!(r.next(Owner::Unregistered, true, |_| true), Step::Reclaim);
        }
    }

    #[test]
    fn an_overlay_that_keeps_its_window_open_gives_the_mouse_back_each_time() {
        let mut r = Reclaim::default();
        for _ in 0..5 {
            assert_eq!(taken(&mut r, 1, Owner::Window(OVERLAY), true), [1]);
            assert_eq!(taken(&mut r, 1, Owner::Unregistered, true), [1]);
            healthy(&mut r, HEALTHY_TO_FORGET);
        }
    }

    #[test]
    fn a_mouse_nobody_holds_is_asked_for_again_until_the_game_ends() {
        let mut r = Reclaim::default();
        let hour = taken(&mut r, 3600, Owner::Unregistered, true);
        assert_eq!(hour[..6], [1, 2, 3, 8, 13, 18]);
        assert!(hour.windows(2).all(|pair| pair[1] - pair[0] <= 5));
        assert_eq!(taken(&mut Reclaim::default(), 20, Owner::Window(OVERLAY), false), hour[..6]);
    }

    #[test]
    fn a_program_that_keeps_the_mouse_is_asked_less_and_less_often() {
        for (owner, first) in [(Owner::Window(OVERLAY), vec![1]), (Owner::Game, vec![1, 2, 3]), (Owner::Untargeted, vec![1, 2, 3])]
        {
            let mut r = Reclaim::default();
            let hour = taken(&mut r, 3600, owner, true);
            assert_eq!(hour[..first.len()], first);
            let gaps: Vec<u32> = hour[first.len() - 1..].windows(2).map(|pair| pair[1] - pair[0]).collect();
            assert_eq!(gaps[..4], [5, 10, 20, 30], "{owner:?}");
            assert!(gaps[3..].iter().all(|&gap| gap == 30), "{owner:?}");
        }
    }

    #[test]
    fn a_program_that_takes_it_back_a_little_later_each_time_wins_too() {
        let mut r = Reclaim::default();
        let mut at = Vec::new();
        let (mut ours_until, mut now) = (0, 0);
        while now < 600 {
            now += 1;
            let owner = if now <= ours_until { Owner::Ours } else { Owner::Window(OVERLAY) };
            if r.next(owner, true, |_| true) == Step::Reclaim {
                at.push(now);
                ours_until = now + 3;
            }
        }
        assert!(at.windows(2).skip(3).all(|pair| pair[1] - pair[0] >= 30), "{at:?}");
    }

    #[test]
    fn the_mouse_comes_back_at_once_when_that_program_lets_go() {
        for (after, alive) in [(Owner::Unregistered, true), (Owner::Unregistered, false), (Owner::Window(OVERLAY), false)] {
            let mut r = Reclaim::default();
            taken(&mut r, 600, Owner::Window(OVERLAY), true);
            assert_eq!(taken(&mut r, 1, after, alive), [1], "{after:?}");
        }
    }

    #[test]
    fn nothing_is_taken_while_the_game_is_behind_and_all_is_forgotten_after() {
        let mut r = Reclaim::default();
        taken(&mut r, 600, Owner::Window(OVERLAY), true);
        for owner in [Owner::Window(OVERLAY), Owner::Game, Owner::Untargeted, Owner::Unregistered] {
            assert_eq!(r.next(owner, false, |_| true), Step::Wait);
        }
        assert_eq!(taken(&mut r, 1, Owner::Window(OVERLAY), true), [1]);
    }

    #[cfg(windows)]
    mod with_windows {
        use super::*;
        use windows_sys::Win32::UI::Input::{RIDEV_INPUTSINK, RIDEV_REMOVE};
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE};

        fn hidden() -> usize {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let none = std::ptr::null_mut();
            let window = unsafe {
                CreateWindowExW(0, class.as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, none, none, std::ptr::null())
            };
            assert!(!window.is_null());
            window as usize
        }

        #[test]
        fn windows_gives_the_registration_back_after_each_way_of_losing_it() {
            let (ours, game, overlay) = (hidden(), hidden(), hidden());
            let mut watch = Watch::default();
            let mut ask = |focused: bool| {
                watch.check(ours, RIDEV_INPUTSINK, game, focused);
                owner_of(ours, game)
            };
            assert!(register(ours, RIDEV_INPUTSINK));
            assert_eq!(ask(true), Owner::Ours);

            assert!(register(overlay, RIDEV_INPUTSINK) && register(0, RIDEV_REMOVE));
            assert_eq!(ask(false), Owner::Unregistered);
            assert_eq!(ask(true), Owner::Ours);

            assert!(register(overlay, 0));
            assert_eq!(ask(false), Owner::Window(overlay));
            assert_eq!(ask(true), Owner::Ours);

            assert!(register(game, 0));
            assert_eq!(ask(true), Owner::Ours);

            assert!(register(0, 0));
            assert_eq!(ask(false), Owner::Untargeted);
            assert_eq!(ask(true), Owner::Ours);

            assert!(register(overlay, RIDEV_INPUTSINK));
            unsafe { DestroyWindow(overlay as _) };
            assert_ne!(ask(false), Owner::Ours);
            assert_eq!(ask(true), Owner::Ours);

            assert!(register(0, RIDEV_REMOVE));
            assert_eq!(std::thread::scope(|scope| scope.spawn(|| ask(true)).join().unwrap()), Owner::Ours);

            assert!(register(0, RIDEV_REMOVE));
            unsafe {
                DestroyWindow(ours as _);
                DestroyWindow(game as _);
            }
        }
    }

    #[test]
    fn the_check_is_on_unless_told_otherwise() {
        assert!(requested(None) && requested(Some("1")) && !requested(Some("0")) && !requested(Some(" Off ")));
    }
}
