// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{SUSPEND_GRACE, lock_app_state_routines};
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::{Console::*, Threading::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quit {
    Window,
    WindowGone,
    Menu,
    Title(u32),
    Launcher,
    Timer,
    Interrupt,
    NewGame,
    Prepare(u32),
    Restart,
    StopFile,
}

pub const RESTART_CODE: u32 = 3011;

pub fn launcher_relaunches() -> bool {
    std::env::var("COROQ_LAUNCHER_RELAUNCHES").is_ok_and(|v| v.trim() == "1")
}

pub fn restart() {
    if launcher_relaunches() {
        tracing::info!(code = RESTART_CODE, "restart: asked by the player (F10), exit 3011: the launcher starts the game again");
        quit(Quit::Restart);
    } else {
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        tracing::info!(
            ?args,
            "restart: asked by the player (F10): the engine starts again with its command line once the title has suspended"
        );
        quit_then(Quit::Restart, Box::new(move || super::spawn_relaunch(args)));
    }
}

impl Quit {
    fn code(self) -> u32 {
        match self {
            Quit::Title(code) | Quit::Prepare(code) => code,
            Quit::Restart if launcher_relaunches() => RESTART_CODE,
            _ => 0,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Quit::Window => "the window's close",
            Quit::WindowGone => "the game window was destroyed",
            Quit::Menu => "the layer's menu",
            Quit::Title(_) => "the title ended itself",
            Quit::Launcher => "the launcher asked",
            Quit::Timer => "COROQ_EXIT_AFTER_SECONDS",
            Quit::Interrupt => "Ctrl+C or the console's close",
            Quit::NewGame => "a new game (XLaunchNewGame)",
            Quit::Prepare(_) => "the prepare pass ended",
            Quit::Restart => "a restart asked by the player (F10)",
            Quit::StopFile => "COROQ_PGO_STOP_FILE",
        }
    }

    fn suspends(self) -> bool {
        !matches!(self, Quit::Title(_) | Quit::Prepare(_))
    }

    fn packed(self) -> u64 {
        let kind: u64 = match self {
            Quit::Window => 1,
            Quit::WindowGone => 10,
            Quit::Menu => 2,
            Quit::Title(_) => 3,
            Quit::Launcher => 4,
            Quit::Timer => 5,
            Quit::Interrupt => 6,
            Quit::NewGame => 7,
            Quit::Prepare(_) => 8,
            Quit::Restart => 9,
            Quit::StopFile => 11,
        };
        kind << 32 | u64::from(self.code())
    }

    fn unpacked(word: u64) -> Option<Quit> {
        let code = word as u32;
        Some(match word >> 32 {
            1 => Quit::Window,
            10 => Quit::WindowGone,
            2 => Quit::Menu,
            3 => Quit::Title(code),
            4 => Quit::Launcher,
            5 => Quit::Timer,
            6 => Quit::Interrupt,
            7 => Quit::NewGame,
            8 => Quit::Prepare(code),
            9 => Quit::Restart,
            11 => Quit::StopFile,
            _ => return None,
        })
    }
}

static WHY: AtomicU64 = AtomicU64::new(0);
static REQUEST: OnceLock<OwnedHandle> = OnceLock::new();
static ENDING: OnceLock<OwnedHandle> = OnceLock::new();
static THEN: Mutex<Option<Box<dyn FnOnce() + Send>>> = Mutex::new(None);
static STEP: AtomicU8 = AtomicU8::new(0);
const STEPS: [&str; 7] = [
    "not begun",
    "the title's suspend routines",
    "the new game's start",
    "the card's queues and the swap chain",
    "the caches",
    "the last game save updates",
    "ExitProcess (the drivers let go)",
];
const WATCHER_MARGIN: Duration = Duration::from_secs(5);
const WATCHDOG_SAVE_GRACE: Duration = Duration::from_secs(3);
static EXIT: OnceLock<(Instant, u32, bool)> = OnceLock::new();

pub fn event_name(pid: u32) -> String {
    format!("Local\\Coroq-Quit-{pid}")
}

pub fn signal(pid: u32) -> io::Result<bool> {
    let name: Vec<u16> = event_name(pid).encode_utf16().chain([0]).collect();
    unsafe {
        let handle = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if handle.is_null() {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) { Ok(false) } else { Err(error) };
        }
        let handle = OwnedHandle::from_raw_handle(handle);
        if SetEvent(handle.as_raw_handle()) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(true)
}

fn say_pid() {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "coroq-state pid {}", std::process::id());
    let _ = out.flush();
}

pub fn clean() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_CLEAN_SHUTDOWN").map_or(true, |v| v.trim() != "0"))
}

pub fn deadline() -> Duration {
    let s = std::env::var("COROQ_QUIT_DEADLINE_S")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(15, |s| s.clamp(2, 120));
    Duration::from_secs(s)
}

pub fn quit(why: Quit) {
    ask(why, None);
}

pub(crate) fn quit_then(why: Quit, then: Box<dyn FnOnce() + Send>) {
    ask(why, Some(then));
}

fn ask(why: Quit, then: Option<Box<dyn FnOnce() + Send>>) {
    let Some(request) = REQUEST.get().filter(|_| clean()) else {
        super::end_guest(why.name(), then.unwrap_or_else(|| Box::new(|| {})));
        return;
    };
    if WHY.compare_exchange(0, why.packed(), Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    if let Some(then) = then {
        *THEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(then);
    }
    unsafe { SetEvent(request.as_raw_handle()) };
}

pub fn exit_clean(why: Quit) -> ! {
    if !clean() {
        crate::modules::storage::xgamesave::drain_on_exit("the title's exit");
        coroq_gpu::diag::unclean_end::clean_exit();
        coroq_base::logging::shutdown();
        unsafe { TerminateProcess(GetCurrentProcess(), why.code()) };
        loop {
            std::thread::park();
        }
    }
    if WHY.compare_exchange(0, why.packed(), Ordering::AcqRel, Ordering::Acquire).is_err() {
        loop {
            unsafe { WaitForSingleObject(GetCurrentProcess(), INFINITE) };
        }
    }
    begin(why);
    finish()
}

pub fn requested() -> bool {
    WHY.load(Ordering::Acquire) != 0
}

unsafe extern "system" fn control(event: u32) -> i32 {
    match event {
        CTRL_C_EVENT => {
            quit(Quit::Interrupt);
            1
        }
        CTRL_CLOSE_EVENT => {
            quit(Quit::Interrupt);
            unsafe { WaitForSingleObject(GetCurrentProcess(), INFINITE) };
            1
        }
        _ => 0,
    }
}

pub fn watch_parent() -> io::Result<()> {
    let folder = std::env::args_os().nth(2).map(std::path::PathBuf::from);
    let wait = deadline() + WATCHER_MARGIN;
    unsafe {
        let parent = GetStdHandle(STD_INPUT_HANDLE);
        let ending = GetStdHandle(STD_ERROR_HANDLE);
        let pid = GetProcessId(parent);
        if pid == 0 {
            return Err(io::Error::last_os_error());
        }
        match WaitForMultipleObjects(2, [parent, ending].as_ptr(), 0, INFINITE) {
            WAIT_OBJECT_0 => Ok(()),
            1 => match WaitForSingleObject(parent, wait.as_millis() as u32) {
                WAIT_OBJECT_0 => Ok(()),
                WAIT_TIMEOUT if TerminateProcess(parent, 0) != 0 => {
                    if let Some(folder) = folder {
                        let line = format!(
                            "{}\n",
                            coroq_base::logging::plain(
                                tracing::Level::WARN,
                                &format!(
                                    "quit: the engine (process {pid}) had not ended {} s after its clean exit began: the watcher ended it",
                                    wait.as_secs()
                                )
                            )
                        );
                        let _ = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(folder.join("quit-watch.txt"))
                            .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
                    }
                    Ok(())
                }
                _ => Err(io::Error::last_os_error()),
            },
            _ => Err(io::Error::last_os_error()),
        }
    }
}

fn timer(seconds: Option<&str>) -> io::Result<u64> {
    seconds.unwrap_or("0").trim().parse::<u64>().map_err(|_| {
        io::Error::new(io::ErrorKind::InvalidInput, "COROQ_EXIT_AFTER_SECONDS requires whole seconds")
    })
}

pub fn install_shutdown_handling() -> io::Result<()> {
    start_profile_checkpoints();
    install_with(|| {
        let mut watcher = Command::new(std::env::current_exe()?);
        watcher.arg("--watch-shutdown");
        if let Some(folder) = coroq_base::logging::log_dir() {
            watcher.arg(folder);
        }
        Ok(watcher)
    })?;
    start_stop_file_watch();
    Ok(())
}

const STOP_FILE: &str = "COROQ_PGO_STOP_FILE";

#[cold]
#[inline(never)]
fn start_stop_file_watch() {
    let Some(path) = std::env::var_os(STOP_FILE).filter(|p| !p.is_empty()).map(std::path::PathBuf::from) else {
        return;
    };
    if path.exists() {
        match std::fs::remove_file(&path) {
            Ok(()) => tracing::info!(path = %path.display(), "quit: an earlier run's stop file ({STOP_FILE}) removed"),
            Err(error) => {
                tracing::warn!(
                    path = %path.display(),
                    %error,
                    "quit: an earlier run's stop file ({STOP_FILE}) could not be removed: not watched"
                );
                return;
            }
        }
    }
    let shown = path.display().to_string();
    let started = std::thread::Builder::new()
        .name("coroq-stop-file".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                if path.exists() {
                    tracing::info!(path = %path.display(), "quit: the stop file ({STOP_FILE}) is there: the game ends");
                    quit(Quit::StopFile);
                    return;
                }
            }
        })
        .is_ok();
    tracing::info!(path = %shown, started, "quit: the game ends once the stop file ({STOP_FILE}) exists");
}

fn install_with(watcher: impl FnOnce() -> io::Result<Command>) -> io::Result<()> {
    if !clean() {
        tracing::info!("quit: the clean exit is off (COROQ_CLEAN_SHUTDOWN=0): the title is suspended, then the process terminated");
        say_pid();
        return Ok(());
    }
    let seconds = timer(std::env::var("COROQ_EXIT_AFTER_SECONDS").ok().as_deref())?;
    let ending = start_watcher(watcher()?)?;
    let name: Vec<u16> = event_name(std::process::id()).encode_utf16().chain([0]).collect();
    let request = unsafe {
        let handle = CreateEventW(std::ptr::null(), 1, 0, name.as_ptr());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(handle)
    };
    let waited = request.try_clone()?;
    REQUEST.set(request).map_err(|_| io::Error::other("the quit event is already made"))?;
    let _ = ENDING.set(ending);
    say_pid();
    std::thread::Builder::new().name("coroq-quit".into()).spawn(move || {
        let start = Instant::now();
        loop {
            let timeout = if seconds == 0 {
                INFINITE
            } else {
                let left = Duration::from_secs(seconds).saturating_sub(start.elapsed());
                left.as_millis().min(u128::from(INFINITE - 1)) as u32
            };
            if unsafe { WaitForSingleObject(waited.as_raw_handle(), timeout) } == WAIT_OBJECT_0 {
                break;
            }
            if seconds != 0 && start.elapsed() >= Duration::from_secs(seconds) {
                let _ = WHY.compare_exchange(0, Quit::Timer.packed(), Ordering::AcqRel, Ordering::Acquire);
                break;
            }
        }
        let _ = WHY.compare_exchange(0, Quit::Launcher.packed(), Ordering::AcqRel, Ordering::Acquire);
        let why = Quit::unpacked(WHY.load(Ordering::Acquire)).unwrap_or(Quit::Launcher);
        begin(why);
        if why.suspends() {
            suspend();
        }
        if let Some(then) = THEN.lock().unwrap_or_else(|e| e.into_inner()).take() {
            STEP.store(2, Ordering::Relaxed);
            then();
        }
        finish()
    })?;
    unsafe { SetConsoleCtrlHandler(None, 0) };
    if unsafe { SetConsoleCtrlHandler(Some(control), 1) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_INVALID_HANDLE as i32) {
            return Err(error);
        }
    }
    tracing::info!(
        event = %event_name(std::process::id()),
        deadline_s = deadline().as_secs(),
        exit_after_s = seconds,
        "quit: the clean exit is ready: every door (the window's close, the menu, the title, the launcher's event) ends the \
         game the same way, under a watchdog (COROQ_CLEAN_SHUTDOWN=0: the old end)"
    );
    Ok(())
}

fn begin(why: Quit) {
    use coroq_gpu::diag::exit_origin::{self, Event};

    coroq_base::shortcuts::window_in_front(false);
    write_profile();
    let save = !matches!(why, Quit::Prepare(_));
    let _ = EXIT.set((Instant::now(), why.code(), save));
    if let Some(ending) = ENDING.get() {
        unsafe { SetEvent(ending.as_raw_handle()) };
    }
    let wait = deadline();
    let code = why.code();
    let _ = std::thread::Builder::new().name("coroq-quit-watchdog".into()).spawn(move || {
        std::thread::sleep(wait);
        let step = STEPS[usize::from(STEP.load(Ordering::Relaxed)).min(STEPS.len() - 1)];
        let unwritten = crate::modules::storage::xgamesave::unwritten_after(WATCHDOG_SAVE_GRACE);
        coroq_base::logging::shutdown();
        coroq_base::logging::append(&coroq_base::logging::plain(
            tracing::Level::ERROR,
            &overdue(wait, step, unwritten),
        ));
        unsafe { TerminateProcess(GetCurrentProcess(), code) };
    });
    exit_origin::record(match why {
        Quit::Title(_) => Event::TitleQuit(code),
        _ => Event::OtherQuit(code),
    });
    tracing::info!(
        why = why.name(),
        code,
        deadline_s = wait.as_secs(),
        "quit: the game ends cleanly (the windows hidden, the title's suspend, the card's queues, the caches, then ExitProcess)"
    );
    coroq_loader::cpu_sampler_flush(Duration::from_secs(8));
    coroq_gpu::presentation::window::shutdown_trace(&format!(
        "exit requested: {}, code {code}",
        why.name()
    ));
    if why.suspends() {
        crate::modules::input::gameinput::leave_menu::before_exit();
    }
    crate::modules::media::quiet_exit::begin();
    coroq_gpu::presentation::window::hide_for_quit();
    crate::modules::input::gameinput::release_pads();
    crate::settings::keep_choices_for_next_start();
    crate::settings::keep_window_place();
}

fn overdue(deadline: Duration, step: &str, unwritten: u64) -> String {
    let saves = match unwritten {
        0 => String::new(),
        n => format!("; game save updates still being written: {n}"),
    };
    format!(
        "quit: the clean exit took more than {} s (at: {step}): the process is ended at once{saves}",
        deadline.as_secs()
    )
}

fn suspend() {
    STEP.store(1, Ordering::Relaxed);
    let began = Instant::now();
    let callbacks = lock_app_state_routines().clone();
    let count = callbacks.len();
    let (done, suspended) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("coroq-suspend".into()).spawn(move || {
        coroq_telemetry::thread_name("coroq: title suspend routines");
        crate::modules::system::placement::title_thread();
        for (_, routine, context) in callbacks {
            routine(1, context as _);
        }
        let _ = done.send(());
    });
    let finished = spawned.is_ok() && suspended.recv_timeout(SUSPEND_GRACE).is_ok();
    tracing::info!(
        routines = count,
        finished,
        ms = began.elapsed().as_millis() as u64,
        "quit: the title's suspend routines {}",
        if finished { "ran" } else { "did not finish in time; the exit goes on" }
    );
}

fn told_to_the_next_run(code: u32) -> u32 {
    if code == RESTART_CODE { 0 } else { code }
}

fn finish() -> ! {
    STEP.store(3, Ordering::Relaxed);
    crate::modules::storage::xgamesave::at_orderly_exit();
    crate::modules::system::xmem::alias_pool_line("at the exit");
    let (left, waited_ms) = coroq_gpu::pipeline::stop_making(Duration::from_secs(5));
    tracing::info!(left, waited_ms, "quit: no new pipeline; the ones being made are done");
    coroq_gpu::presentation::window::shutdown_trace(&format!(
        "pipeline creation stopped: {left} left after {waited_ms} ms"
    ));
    let (left, waited_ms) = coroq_gpu::presentation::upscale::stop_making(Duration::from_secs(3));
    if left + waited_ms > 0 {
        tracing::info!(left, waited_ms, "quit: no new DLSS feature or DLSS 5 model; the one being made was waited for");
    }
    coroq_gpu::presentation::window::exit_with_gpu_idle(|| {
        let (began, code, save) = *EXIT.get().unwrap_or(&(Instant::now(), 0, true));
        STEP.store(4, Ordering::Relaxed);
        let caches = Instant::now();
        if save {
            coroq_gpu::pipeline::save_pipeline_cache();
        }
        let caches_ms = caches.elapsed().as_millis() as u64;
        STEP.store(5, Ordering::Relaxed);
        crate::modules::storage::xgamesave::drain_on_exit("the end of the process");
        STEP.store(6, Ordering::Relaxed);
        tracing::info!(
            code,
            caches_ms,
            ms = began.elapsed().as_millis() as u64,
            "quit: the card is idle and the caches written; the process ends (ExitProcess)"
        );
        coroq_gpu::presentation::upscale::nr::clean_exit(told_to_the_next_run(code));
        coroq_loader::clean_exit();
        coroq_base::logging::shutdown();
        coroq_base::logging::flush();
        coroq_loader::report::process_ends(code);
        unsafe { ExitProcess(code) }
    })
}

fn start_watcher(mut watcher: Command) -> io::Result<OwnedHandle> {
    let (event, parent) = unsafe {
        let handle = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let event = OwnedHandle::from_raw_handle(handle);
        let me = GetCurrentProcess();
        let mut copy = std::ptr::null_mut();
        if DuplicateHandle(
            me,
            me,
            me,
            &mut copy,
            PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            0,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        (event, OwnedHandle::from_raw_handle(copy))
    };
    watcher
        .stdin(Stdio::from(parent))
        .stderr(Stdio::from(event.try_clone()?))
        .stdout(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(event)
}

pub fn wait_if_requested() {
    if requested() {
        unsafe { WaitForSingleObject(GetCurrentProcess(), INFINITE) };
    }
}

struct ProfileRuntime {
    write: unsafe extern "C" fn() -> i32,
    reset: unsafe extern "C" fn(),
}

fn profile_runtime() -> Option<&'static ProfileRuntime> {
    static RUNTIME: OnceLock<Option<ProfileRuntime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
            type Found = unsafe extern "system" fn() -> isize;
            let (write, reset) = unsafe {
                let image = GetModuleHandleW(std::ptr::null());
                (
                    GetProcAddress(image, c"__llvm_profile_write_file".as_ptr().cast())?,
                    GetProcAddress(image, c"__llvm_profile_reset_counters".as_ptr().cast())?,
                )
            };
            Some(unsafe {
                ProfileRuntime {
                    write: std::mem::transmute::<Found, unsafe extern "C" fn() -> i32>(write),
                    reset: std::mem::transmute::<Found, unsafe extern "C" fn()>(reset),
                }
            })
        })
        .as_ref()
}

const RESET_AFTER_COMPILE: &str = "COROQ_PGO_RESET_AFTER_COMPILE";

static PROFILE_ENDED: AtomicBool = AtomicBool::new(false);
static PROFILE_RESET: AtomicBool = AtomicBool::new(false);
static PROFILE_ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn profile_merges(file: Option<&std::ffi::OsStr>) -> bool {
    let Some(file) = file else {
        return true;
    };
    let file = file.to_string_lossy();
    file.split('%').skip(1).any(|after| after.trim_start_matches(|c: char| c.is_ascii_digit()).starts_with('m'))
}

fn profile_merges_now() -> bool {
    static MERGES: OnceLock<bool> = OnceLock::new();
    *MERGES.get_or_init(|| profile_merges(std::env::var_os("LLVM_PROFILE_FILE").as_deref()))
}

fn profile_held() -> bool {
    coroq_gpu::pgo_reset_after_compile() && !PROFILE_RESET.load(Ordering::Acquire)
}

fn write_profile_part(runtime: &ProfileRuntime, last: bool) -> Option<i32> {
    let _held = PROFILE_ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    if PROFILE_ENDED.load(Ordering::Acquire) {
        return None;
    }
    if last {
        PROFILE_ENDED.store(true, Ordering::Release);
    }
    unsafe {
        let failed = (runtime.write)();
        if failed == 0 && profile_merges_now() {
            (runtime.reset)();
        }
        Some(failed)
    }
}

fn reset_profile_counters() -> bool {
    let Some(runtime) = profile_runtime() else {
        return false;
    };
    let _held = PROFILE_ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    if !PROFILE_ENDED.load(Ordering::Acquire) {
        unsafe { (runtime.reset)() };
        PROFILE_RESET.store(true, Ordering::Release);
    }
    true
}

#[cold]
#[inline(never)]
fn write_profile() {
    let Some(runtime) = profile_runtime() else {
        return;
    };
    if profile_held() {
        let _held = PROFILE_ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        if !PROFILE_ENDED.swap(true, Ordering::AcqRel) {
            unsafe { (runtime.reset)() };
            tracing::warn!(
                "profile: this process never reached steady play ({RESET_AFTER_COMPILE}): its counts are dropped"
            );
        }
        return;
    }
    if let Some(failed) = write_profile_part(runtime, true) {
        tracing::info!(failed, "quit: the instrumented build's profile written (0) or not (any other value)");
    }
}

pub fn guard_profile_at_exit() {
    unsafe extern "C" {
        fn atexit(callback: extern "C" fn()) -> i32;
    }
    extern "C" fn at_exit() {
        write_profile();
    }
    if coroq_gpu::pgo_reset_after_compile() && profile_runtime().is_some() {
        unsafe { atexit(at_exit) };
    }
}

fn checkpoint_every(value: Option<&str>) -> Option<Duration> {
    let seconds = value.map_or(Some(30), |v| v.trim().parse::<u64>().ok())?;
    (seconds > 0).then_some(Duration::from_secs(seconds))
}

#[cold]
#[inline(never)]
fn start_profile_checkpoints() {
    coroq_gpu::on_pgo_reset(reset_profile_counters);
    let Some(runtime) = profile_runtime() else {
        return;
    };
    let merges = profile_merges_now();
    let after_compile = coroq_gpu::pgo_reset_after_compile();
    tracing::info!(
        merges,
        reset_after_compile = after_compile,
        "instrumented build: {}; {}",
        if merges {
            "each write adds to the profile file, then the counters start again from zero"
        } else {
            "LLVM_PROFILE_FILE has no %m: each write replaces the file with the counts so far"
        },
        if after_compile {
            "nothing is written before start-up and shader compilation are over (COROQ_PGO_RESET_AFTER_COMPILE)"
        } else {
            "the counts start with the process"
        }
    );
    let Some(every) = checkpoint_every(std::env::var("COROQ_PGO_CHECKPOINT_S").ok().as_deref()) else {
        tracing::info!("instrumented build: no checkpoint (COROQ_PGO_CHECKPOINT_S): the counts are written at the exit only");
        return;
    };
    let started = std::thread::Builder::new()
        .name("coroq-pgo-checkpoints".into())
        .spawn(move || {
            let mut first = true;
            loop {
                std::thread::sleep(every);
                if profile_held() {
                    if PROFILE_ENDED.load(Ordering::Acquire) {
                        return;
                    }
                    continue;
                }
                let Some(failed) = write_profile_part(runtime, false) else {
                    return;
                };
                if first || failed != 0 {
                    tracing::info!(failed, "instrumented build: profile checkpoint written (0) or not (any other value)");
                    first = false;
                }
            }
        })
        .is_ok();
    tracing::info!(
        every_s = every.as_secs(),
        started,
        "instrumented build: the counts are written at each checkpoint and at the exit"
    );
}

#[cfg(test)]
mod overdue_tests {
    use super::*;

    #[test]
    fn a_restart_asked_by_the_player_is_no_bad_end_for_the_next_run() {
        assert_eq!([0, RESTART_CODE, 1, 3010].map(told_to_the_next_run), [0, 0, 1, 3010]);
    }

    #[test]
    fn the_last_wait_for_a_save_ends_before_the_watcher_acts() {
        assert!(WATCHDOG_SAVE_GRACE < WATCHER_MARGIN);
    }

    #[test]
    fn a_late_exit_says_where_it_was_and_the_saves_it_left() {
        let line = overdue(Duration::from_secs(15), STEPS[4], 0);
        assert!(line.ends_with("more than 15 s (at: the caches): the process is ended at once"), "{line}");
        let line = overdue(Duration::from_secs(15), STEPS[5], 2);
        assert!(line.ends_with("ended at once; game save updates still being written: 2"), "{line}");
    }
}

#[cfg(test)]
mod profile_tests {
    use super::profile_merges;
    use std::ffi::OsStr;

    #[test]
    fn a_profile_file_merges_with_m_or_without_the_variable() {
        assert!(profile_merges(None));
        assert!(profile_merges(Some(OsStr::new("C:/runs/coroq-%m.profraw"))));
        assert!(profile_merges(Some(OsStr::new("C:/runs/coroq-%p-%4m.profraw"))));
        assert!(!profile_merges(Some(OsStr::new("C:/runs/coroq-%p.profraw"))));
        assert!(!profile_merges(Some(OsStr::new("C:/runs/coroq.profraw"))));
    }
}
