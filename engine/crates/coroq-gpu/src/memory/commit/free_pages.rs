// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Memory::{
    GetProcessHeap, HeapCompact, HeapLock, HeapOptimizeResources, HeapSetInformation, HeapUnlock,
};

#[repr(C)]
struct OptimizeResources {
    version: u32,
    flags: u32,
}

pub(super) fn caches_too() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_HEAP_FREE_PAGES").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "commit: when Windows refuses memory, or is about to, its heap {} (COROQ_HEAP_FREE_PAGES)",
            if on {
                "first lets go of the blocks it keeps ready, then of its free pages, once in ten seconds at most"
            } else {
                "lets go of its free pages alone, as before"
            }
        );
        on
    })
}

const AGAIN_AFTER: Duration = Duration::from_secs(10);

fn due(last: &mut Option<Instant>, now: Instant) -> bool {
    let due = last.is_none_or(|at| now.saturating_duration_since(at) >= AGAIN_AFTER);
    if due {
        *last = Some(now);
    }
    due
}

pub(super) fn give_back(refused_or_about_to_be: bool) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let due_now = || due(&mut LAST.lock().unwrap_or_else(PoisonError::into_inner), Instant::now());
    if refused_or_about_to_be && caches_too() && due_now() {
        give_back_all("Windows' heap let go of the blocks it kept ready and of its free pages (COROQ_HEAP_FREE_PAGES)");
    } else {
        give_back_of(unsafe { GetProcessHeap() }, false);
    }
}

const WORLD_FOR: Duration = Duration::from_secs(2);

fn loaded(world_for: Option<Duration>, pipelines: u64) -> bool {
    pipelines == 0 && world_for.is_some_and(|drawn| drawn >= WORLD_FOR)
}

const STARTED_WITH_MB: u64 = 4 * 1024;

fn started(pipelines: u64, in_ram_mb: u64) -> bool {
    pipelines == 0 && in_ram_mb >= STARTED_WITH_MB
}

pub(crate) fn second() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    static GIVEN: AtomicBool = AtomicBool::new(false);
    let (heap, ram) = (super::compact::heap_after_loading(), super::compact::ram_after_loading());
    let early = !cfg!(test) && super::compact::ram_while_loading() && !STARTED.load(Relaxed);
    tell_what_came_back(TOLD_AFTER);
    if GIVEN.load(Relaxed) || !(heap || ram || early) {
        return;
    }
    let (world_for, pipelines) = (crate::diag::capture::world_drawn_for(), crate::pipeline::waited_for());
    if early && world_for.is_some() {
        STARTED.store(true, Relaxed);
    } else if early && started(pipelines, in_ram_mb()) {
        STARTED.store(true, Relaxed);
        let why = "the game has started and waits for no pipeline";
        return leave_ram(why, "COROQ_RAM_BACK_WHILE_LOADING", false, page_file_on_a_hard_disk);
    }
    if !(heap || ram) || !loaded(world_for, pipelines) {
        return;
    }
    GIVEN.store(true, Relaxed);
    if heap {
        give_back_all(
            "the world is drawn and its pipelines are made; Windows' heap let go of what the loading left free \
             (COROQ_HEAP_BACK_AFTER_LOADING)",
        );
    }
    if ram {
        let why = "the world is drawn and its pipelines are made";
        leave_ram(why, "COROQ_RAM_BACK_AFTER_LOADING", true, page_file_on_a_hard_disk);
    }
}

const TOLD_AFTER: Duration = Duration::from_secs(60);

struct Left {
    at: Instant,
    had_mb: u64,
    in_file_mb: u64,
}

static LEFT: Mutex<Option<Left>> = Mutex::new(None);

fn in_ram_mb() -> u64 {
    crate::platform::ram::in_ram_and_faults().0 >> 20
}

fn in_page_files_mb() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{ENUM_PAGE_FILE_INFORMATION, K32EnumPageFilesW};
    unsafe extern "system" fn add(
        pages: *mut std::ffi::c_void,
        file: *mut ENUM_PAGE_FILE_INFORMATION,
        _: windows_sys::core::PCWSTR,
    ) -> i32 {
        unsafe { *pages.cast::<usize>() += (*file).TotalInUse };
        1
    }
    let mut pages = 0usize;
    unsafe { K32EnumPageFilesW(Some(add), (&raw mut pages).cast()) };
    pages as u64 * 4096 >> 20
}

fn page_file_on_a_hard_disk() -> Option<String> {
    super::compact::page_disk_asked().then(super::page_disk::on_a_hard_disk).flatten()
}

fn leave_ram_unless(slow: Option<String>, why: &str, switch: &str) {
    match slow {
        Some(file) => tracing::info!(
            "commit: {why}; the game stays in the RAM: {file} is on a hard disk, which Windows could write what left to \
             while the game reads ({switch}; COROQ_RAM_BACK_ASKS_DISK=0: it leaves all the same)"
        ),
        None => leave_ram_here(why, switch),
    }
}

fn leave_ram(why: &'static str, switch: &'static str, playing: bool, slow: fn() -> Option<String>) {
    let made = std::thread::Builder::new().name("coroq-leave-ram".to_owned()).spawn(move || {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        if playing {
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        }
        leave_ram_unless(slow(), why, switch);
    });
    if made.is_err() {
        leave_ram_unless(slow(), why, switch);
    }
}

fn leave_ram_here(why: &str, switch: &str) {
    use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    tell_what_came_back(Duration::ZERO);
    let left = Left { at: Instant::now(), had_mb: in_ram_mb(), in_file_mb: in_page_files_mb() };
    let done = unsafe { K32EmptyWorkingSet(GetCurrentProcess()) } != 0;
    tracing::info!(
        ms = left.at.elapsed().as_millis() as u64,
        done,
        "commit: {why}; the game left the RAM once, {} MB of it, and what it uses again comes back by itself; {} MB are \
         in the PC's page files ({switch})",
        left.had_mb,
        left.in_file_mb
    );
    *LEFT.lock().unwrap_or_else(PoisonError::into_inner) = Some(left);
}

fn tell_what_came_back(after: Duration) {
    let mut left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(then) = left.take_if(|then| then.at.elapsed() >= after) {
        tracing::info!(
            "commit: {} s after the game left the RAM, {} MB of it are there again out of {} MB; {} MB are in the PC's \
             page files, for {} MB just before",
            then.at.elapsed().as_secs(),
            in_ram_mb(),
            then.had_mb,
            in_page_files_mb(),
            then.in_file_mb
        );
    }
}

fn give_back_all(said: &str) {
    let (before, started) = (super::private(), Instant::now());
    give_back_of(unsafe { GetProcessHeap() }, true);
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let after = super::private();
    tracing::info!(ms = format_args!("{ms:.1}"), private_mb = before >> 20, after_mb = after >> 20, "commit: {said}");
}

fn give_back_of(heap: HANDLE, caches_too: bool) {
    let _hurry = crate::platform::hurry::Hurry::new();
    let held = caches_too && unsafe { HeapLock(heap) } != 0;
    if caches_too {
        let asked = OptimizeResources { version: 1, flags: 0 };
        let len = size_of::<OptimizeResources>();
        unsafe { HeapSetInformation(heap, HeapOptimizeResources, (&raw const asked).cast(), len) };
    }
    unsafe { HeapCompact(heap, 0) };
    if held {
        unsafe { HeapUnlock(heap) };
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Memory::{HEAP_SUMMARY, HeapAlloc, HeapCreate, HeapDestroy, HeapFree, HeapSummary};

    use super::*;

    fn held(heap: HANDLE) -> [usize; 2] {
        let mut sum = HEAP_SUMMARY { cb: size_of::<HEAP_SUMMARY>() as u32, ..Default::default() };
        assert_ne!(unsafe { HeapSummary(heap, 0, &mut sum) }, 0);
        [sum.cbAllocated, sum.cbCommitted]
    }

    #[test]
    fn a_game_that_leaves_the_ram_loses_nothing() {
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        const PAGE: usize = 4096;
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "a_game_that_leaves_the_ram_loses_nothing", false);
        }
        let mut held = vec![0u8; 64 << 20];
        held.chunks_mut(PAGE).enumerate().for_each(|(n, page)| page.fill(n as u8));
        leave_ram_here("this test asks for it", "no switch");
        let left = LEFT.lock().unwrap().take().expect("what it had is kept to be told later");
        assert!(left.had_mb >= 64 && in_ram_mb() < 32, "{} MB before, {} MB after", left.had_mb, in_ram_mb());
        assert!(held.chunks(PAGE).enumerate().all(|(n, page)| page.iter().all(|&b| b == n as u8)));
        assert!(in_ram_mb() >= 64, "what is used comes back");
        assert!(left.in_file_mb < 1 << 24, "{} MB in the page files", left.in_file_mb);
        for playing in [false, true] {
            leave_ram("this test asks for it on another thread", "no switch", playing, || None);
            let asked = Instant::now();
            while LEFT.lock().unwrap().is_none() {
                assert!(asked.elapsed() < Duration::from_secs(30), "that thread left nothing");
                std::thread::sleep(Duration::from_millis(5));
            }
            let left = LEFT.lock().unwrap().take().expect("it was there");
            assert!(left.had_mb >= 64, "{} MB before", left.had_mb);
            assert!(held.chunks(PAGE).enumerate().all(|(n, page)| page.iter().all(|&b| b == n as u8)));
        }
    }

    #[test]
    fn the_game_stays_in_the_ram_where_the_page_file_is_on_a_hard_disk() {
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        if !is_the_child() {
            let name = "the_game_stays_in_the_ram_where_the_page_file_is_on_a_hard_disk";
            return in_a_process_of_its_own(module_path!(), name, false);
        }
        let held = vec![1u8; 64 << 20];
        leave_ram_unless(Some(r"D:\pagefile.sys".to_owned()), "this test asks for it", "no switch");
        assert!(LEFT.lock().unwrap().is_none() && in_ram_mb() >= 64, "{} MB are there", in_ram_mb());
        leave_ram_unless(None, "this test asks for it", "no switch");
        assert!(LEFT.lock().unwrap().is_some() && in_ram_mb() < 32, "{} MB are there", in_ram_mb());
        assert!(held.iter().all(|&byte| byte == 1));
    }

    #[test]
    fn the_sound_stays_when_the_game_leaves_the_ram() {
        use windows_sys::Win32::System::Memory::{SetProcessWorkingSetSizeEx, VirtualLock};
        use windows_sys::Win32::System::ProcessStatus::{K32QueryWorkingSetEx, PSAPI_WORKING_SET_EX_INFORMATION};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;

        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        const PAGE: usize = 4096;
        const SOUND: usize = 8 << 20;
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "the_sound_stays_when_the_game_leaves_the_ram", false);
        }
        let held = vec![1u8; 64 << 20];
        let sound = (held.as_ptr() as usize).next_multiple_of(PAGE);
        assert_ne!(unsafe { SetProcessWorkingSetSizeEx(GetCurrentProcess(), 32 << 20, 1 << 30, 0) }, 0);
        assert_ne!(unsafe { VirtualLock(sound as *const _, SOUND) }, 0);
        leave_ram_here("this test asks for it", "no switch");
        let mut pages: Vec<_> = (0..SOUND / PAGE)
            .map(|n| PSAPI_WORKING_SET_EX_INFORMATION {
                VirtualAddress: (sound + n * PAGE) as *mut _,
                ..Default::default()
            })
            .collect();
        let bytes = size_of_val(pages.as_slice()) as u32;
        assert_ne!(unsafe { K32QueryWorkingSetEx(GetCurrentProcess(), pages.as_mut_ptr().cast(), bytes) }, 0);
        let there = pages.iter().filter(|page| unsafe { page.VirtualAttributes.Flags } & 1 == 1).count();
        assert_eq!(there, pages.len(), "pages locked for the sound that are still in the RAM");
        assert!(in_ram_mb() < 32, "the rest left: {} MB are there", in_ram_mb());
        assert!(held.iter().all(|&byte| byte == 1));
    }

    #[test]
    fn the_loading_is_over_once_the_world_is_drawn_and_no_pipeline_is_waited_for() {
        let drawn = |seconds| Some(Duration::from_secs(seconds));
        assert!(!loaded(None, 0) && !loaded(drawn(1), 0) && !loaded(drawn(60), 1));
        assert!(loaded(drawn(2), 0));
    }

    #[test]
    fn the_start_is_over_once_the_game_holds_4_gb_and_waits_for_no_pipeline() {
        assert!(started(0, 4096) && started(0, 9000));
        assert!(!started(0, 4095), "nothing much to leave yet");
        assert!(!started(1, 9000), "a pipeline is waited for");
    }

    #[test]
    fn the_blocks_kept_ready_are_asked_for_once_in_ten_seconds_at_most() {
        let (start, mut last) = (Instant::now(), None);
        let asked = [0, 1, 9, 10, 19, 20].map(|s| due(&mut last, start + Duration::from_secs(s)));
        assert_eq!(asked, [true, false, false, true, false, true]);
    }

    fn freed_all_over(heap: HANDLE, turns: usize) -> Vec<(*mut u8, usize)> {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut below = |most: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % most
        };
        let mut kept = Vec::new();
        for _ in 0..turns {
            let mut blocks: Vec<(*mut u8, usize)> = (0..30_000)
                .map(|_| {
                    let len = match below(100) {
                        0..80 => 16 + below(496),
                        80..97 => 512 + below(7_680),
                        _ => 8_192 + below(122_880),
                    } as usize;
                    let at = unsafe { HeapAlloc(heap, 0, len) }.cast::<u8>();
                    assert!(!at.is_null());
                    unsafe { at.write_bytes(len as u8, len) };
                    (at, len)
                })
                .collect();
            for i in (1..blocks.len()).rev() {
                blocks.swap(i, below(i as u64 + 1) as usize);
            }
            for (at, _) in blocks.drain(3_000..) {
                assert_ne!(unsafe { HeapFree(heap, 0, at.cast()) }, 0);
            }
            kept.append(&mut blocks);
        }
        kept
    }

    #[test]
    fn a_heap_another_thread_is_inside_of_is_waited_for_and_gives_its_pages_back() {
        let heap = unsafe { HeapCreate(0, 0, 0) };
        freed_all_over(heap, 2);
        let [used, before] = held(heap);
        let (at, inside) = (heap as usize, std::sync::Barrier::new(2));
        std::thread::scope(|threads| {
            threads.spawn(|| {
                assert_ne!(unsafe { HeapLock(at as HANDLE) }, 0);
                inside.wait();
                std::thread::sleep(Duration::from_millis(20));
                assert_ne!(unsafe { HeapUnlock(at as HANDLE) }, 0);
            });
            inside.wait();
            give_back_of(heap, true);
        });
        let [_, after] = held(heap);
        println!("{} MB used, {} MB held, then {} MB", used >> 20, before >> 20, after >> 20);
        assert!(before - after >= (before - used) / 4, "{used} used, {before} bytes held then {after}");
        unsafe { HeapDestroy(heap) };
    }

    #[test]
    fn a_slow_thread_hurries_while_it_holds_the_heap_and_goes_back_to_its_own_pace() {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetCurrentThreadId, GetThreadPriority, OpenThread, SetThreadPriority,
            THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_HIGHEST, THREAD_QUERY_LIMITED_INFORMATION,
        };
        let heap = unsafe { HeapCreate(0, 0, 0) };
        let (at, inside) = (heap as usize, std::sync::Barrier::new(2));
        let me = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, GetCurrentThreadId()) } as usize;
        let pace = || unsafe { GetThreadPriority(me as HANDLE) };
        let usual = pace();
        assert_ne!(unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) }, 0);
        for caches_too in [true, false] {
            std::thread::scope(|threads| {
                let seen = threads.spawn(|| {
                    assert_ne!(unsafe { HeapLock(at as HANDLE) }, 0);
                    inside.wait();
                    let until = Instant::now() + Duration::from_secs(5);
                    while pace() != THREAD_PRIORITY_HIGHEST && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    let seen = pace();
                    assert_ne!(unsafe { HeapUnlock(at as HANDLE) }, 0);
                    seen
                });
                inside.wait();
                give_back_of(heap, caches_too);
                assert_eq!(seen.join().unwrap(), THREAD_PRIORITY_HIGHEST);
            });
            assert_eq!(pace(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        unsafe {
            SetThreadPriority(GetCurrentThread(), usual);
            CloseHandle(me as HANDLE);
            HeapDestroy(heap);
        }
    }

    #[test]
    fn what_was_freed_all_over_a_heap_goes_back_to_windows_and_the_rest_keeps_its_bytes() {
        let heap = unsafe { HeapCreate(0, 0, 0) };
        let kept = freed_all_over(heap, 4);
        let [used, before] = held(heap);
        give_back_of(heap, false);
        let [_, alone] = held(heap);
        give_back_of(heap, true);
        let [still_used, after] = held(heap);
        println!(
            "{} MB used of {} MB; its free pages alone let go: {} MB, the blocks kept ready too: {} MB",
            used >> 20,
            before >> 20,
            alone >> 20,
            after >> 20
        );
        assert_eq!(still_used, used);
        assert!(alone - after >= (alone - used) / 4, "{used} used, {alone} bytes held then {after}");
        for &(at, len) in &kept {
            assert!(unsafe { std::slice::from_raw_parts(at, len) }.iter().all(|&b| b == len as u8));
        }
        unsafe { HeapDestroy(heap) };
    }
}
