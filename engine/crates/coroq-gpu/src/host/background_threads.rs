// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;
use windows_sys::Win32::System::SystemInformation::SYSTEM_CPU_SET_INFORMATION_0_0 as CpuSet;

pub(crate) use crate::platform::own_threads::ids as our_threads;
use crate::platform::processors::slower::{self, Slower};
use crate::platform::processors::speed::Speed;

mod load;

pub(super) const PREFIX: &str = "D3D Background Thread";

const PERIOD: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Low,
    Slower,
    Off,
    Abreast,
}

pub(super) fn mode_of(value: Option<&str>) -> Mode {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if v == "low" || v == "1" => Mode::Low,
        Some(v) if v == "slower" => Mode::Slower,
        _ => Mode::Off,
    }
}

fn possible(asked: Mode, slower: impl FnOnce() -> bool) -> Mode {
    if asked == Mode::Slower && !slower() { Mode::Off } else { asked }
}

fn rule_of(value: Option<&str>) -> Mode {
    possible(mode_of(value), || slower_processors().is_some())
}

fn slower_processors() -> Option<&'static Slower> {
    static SAID: std::sync::Once = std::sync::Once::new();
    let here = slower::here();
    if here.is_none() {
        SAID.call_once(|| {
            tracing::warn!(
                target: "coroq_gpu::host",
                "driver background threads: COROQ_DRIVER_BG_THREADS=slower does nothing here, it needs an Intel \
                 processor with {} logical processors or more that are slower than the others; they are left as they are",
                slower::AT_LEAST
            );
        });
    }
    here
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let value = std::env::var("COROQ_DRIVER_BG_THREADS").ok();
        mode_in(preparing() && freed(), value.as_deref())
    })
}

pub(crate) fn freed() -> bool {
    static FREED: OnceLock<bool> = OnceLock::new();
    *FREED.get_or_init(freed_in_preparation)
}

fn freed_in_preparation() -> bool {
    let lever = super::vendor_profile::Lever::PrecompileDriverBgFree;
    let vendor = super::vendor_profile::vendor();
    let freed = freed_on(std::env::var(lever.switch()).ok().as_deref(), vendor);
    if !freed {
        tracing::info!(
            target: "coroq_gpu::host",
            "precompile: the runtime's background threads keep the game's low placement on this \
             card [{vendor:#06x}] (vendor profile; {}=1 leaves them free)",
            lever.switch()
        );
    }
    freed
}

fn freed_on(value: Option<&str>, vendor: u32) -> bool {
    let lever = super::vendor_profile::Lever::PrecompileDriverBgFree;
    super::vendor_profile::state(lever, value, vendor) != Some(false)
}

static PREPARATION: AtomicBool = AtomicBool::new(false);

pub(crate) fn for_preparation() {
    PREPARATION.store(true, Relaxed);
}

pub(super) fn preparing() -> bool {
    PREPARATION.load(Relaxed)
}

fn mode_in(preparation: bool, value: Option<&str>) -> Mode {
    if preparation {
        Mode::Off
    } else {
        rule_of(value)
    }
}

static QUIET: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_quiet(on: bool) {
    QUIET.store(on, Relaxed);
}

fn game_rule() -> Mode {
    static RULE: OnceLock<Mode> = OnceLock::new();
    *RULE.get_or_init(|| rule_of(std::env::var("COROQ_DRIVER_BG_THREADS").ok().as_deref()))
}

pub(crate) fn beside_the_workers() -> bool {
    placement() == Mode::Abreast
}

fn placement() -> Mode {
    let abreast = || abreast_on() && preparing() && freed() && crate::pipeline::offline::maximum();
    placement_in(QUIET.load(Relaxed), mode(), game_rule(), abreast)
}

fn placement_in(quiet: bool, own: Mode, rule: Mode, abreast: impl FnOnce() -> bool) -> Mode {
    if quiet {
        rule
    } else if own == Mode::Off && abreast() {
        Mode::Abreast
    } else {
        own
    }
}

const ABREAST: &str = "COROQ_PREP_DRIVER_ABREAST";

fn abreast_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| abreast_of(std::env::var(ABREAST).ok().as_deref()))
}

fn abreast_of(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(super) fn is_background(name: &str) -> bool {
    name.starts_with(PREFIX)
}

pub(super) fn last_processors(mask: usize) -> Vec<u32> {
    let n = if mask.count_ones() >= 4 { 2 } else { 1 };
    (0..usize::BITS).rev().filter(|&i| mask & (1 << i) != 0).take(n).collect()
}

pub(super) fn last_cores(mask: usize, cores: &[(u32, u8)]) -> Vec<u32> {
    let n = if mask.count_ones() >= 4 { 2 } else { 1 };
    let mut seen = Vec::new();
    let mut picked = Vec::new();
    for i in (0..usize::BITS).rev().filter(|&i| mask & (1 << i) != 0) {
        if let Some(&(_, core)) = cores.iter().find(|&&(logical, _)| logical == i) {
            if seen.contains(&core) {
                continue;
            }
            seen.push(core);
        }
        picked.push(i);
        if picked.len() == n {
            break;
        }
    }
    picked
}

fn cores_apart() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_DRIVER_BG_CORES").map_or(true, |v| v.trim() != "0"))
}

fn chosen_processors(mask: usize) -> Vec<u32> {
    if !cores_apart() {
        return last_processors(mask);
    }
    let cores: Vec<(u32, u8)> = cpu_sets().iter().map(|s| (s.logical, s.core)).collect();
    if cores.is_empty() { last_processors(mask) } else { last_cores(mask, &cores) }
}

static SET: AtomicU64 = AtomicU64::new(0);

pub(crate) fn said() -> String {
    match placement() {
        Mode::Off => "left as they are (COROQ_DRIVER_BG_THREADS: off by default, low or slower places them)".to_owned(),
        Mode::Abreast => format!("{} set to the priority of the workers since the start ({ABREAST}=0: left idle)", SET.load(Relaxed)),
        Mode::Low => format!(
            "{} set to the idle priority on the last logical processors since the start (COROQ_DRIVER_BG_THREADS=low)",
            SET.load(Relaxed)
        ),
        Mode::Slower => format!(
            "{} kept on the slower processors since the start, their priority as it was (COROQ_DRIVER_BG_THREADS=slower)",
            SET.load(Relaxed)
        ),
    }
}

pub(super) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let first = placement();
        let measure = load::enabled(std::env::var("COROQ_DRIVER_BG_LOAD").ok().as_deref());
        let work = load::work_on(std::env::var("COROQ_DRIVER_WORK_LOG").ok().as_deref());
        let policy = match first {
            Mode::Low => "low",
            Mode::Slower => "slower",
            Mode::Off | Mode::Abreast => "off",
        };
        tracing::info!(
            target: "coroq_gpu::host",
            "driver background settings: COROQ_DRIVER_BG_THREADS={policy} COROQ_DRIVER_BG_LOAD={} \
             COROQ_DRIVER_WORK_LOG={} COROQ_DRIVER_BG_CORES={}",
            u8::from(measure),
            u8::from(work),
            u8::from(cores_apart())
        );
        let watched = if PREPARATION.load(Relaxed) { Mode::Low } else { first };
        if work {
            *MINUTE.lock().unwrap_or_else(|e| e.into_inner()) = Some(load::Minute::new());
        }
        let Some(mut watch) = Watch::new(watched, measure || work) else {
            return;
        };
        let made = std::thread::Builder::new()
            .name("coroq-driver-threads".to_owned())
            .spawn(move || {
                let mut speed = if PREPARATION.load(Relaxed) { None } else { Speed::watch() };
                loop {
                    watch.pass(placement(), minute_due(), our_threads, load::read);
                    if let Some(speed) = &mut speed {
                        speed.pass();
                    }
                    std::thread::sleep(PERIOD);
                }
            });
        if let Err(e) = made {
            tracing::warn!(
                target: "coroq_gpu::host",
                error = %e,
                "driver background threads: could not start the monitor"
            );
        }
    });
}

static MINUTE: Mutex<Option<load::Minute>> = Mutex::new(None);

pub(crate) fn busy_ticks() -> u64 {
    our_threads().into_iter().filter_map(load::read).map(|t| t.ticks()).sum()
}

pub(crate) fn work_at_end() {
    if let Some(minute) = MINUTE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        minute.pass(&our_threads(), load::read, true);
    }
}

fn minute_due() -> bool {
    MINUTE.try_lock().is_ok_and(|minute| minute.as_ref().is_some_and(load::Minute::due))
}

fn minute_pass(threads: &[u32]) {
    if let Ok(mut guard) = MINUTE.try_lock()
        && let Some(minute) = guard.as_mut()
    {
        minute.pass(threads, load::read, false);
    }
}

struct Watch {
    done: Option<HashMap<u32, Option<i32>>>,
    done_as: Mode,
    sampler: Option<load::Sampler>,
}

impl Watch {
    fn new(placement: Mode, measure: bool) -> Option<Self> {
        if placement == Mode::Off && !measure {
            return None;
        }
        let sampled = load::enabled(std::env::var("COROQ_DRIVER_BG_LOAD").ok().as_deref());
        Some(Self {
            done: matches!(placement, Mode::Low | Mode::Slower).then(HashMap::new),
            done_as: placement,
            sampler: sampled.then(load::Sampler::default),
        })
    }

    fn reads_the_list(&self, placed: bool, minute: bool) -> bool {
        minute || self.sampler.is_some() || (placed && self.done.is_some())
    }

    fn pass(
        &mut self,
        placement: Mode,
        minute: bool,
        list: impl FnOnce() -> Vec<u32>,
        read: impl FnMut(u32) -> Option<load::Times>,
    ) -> usize {
        let threads = if self.reads_the_list(placement != Mode::Off, minute) { list() } else { Vec::new() };
        if placement != self.done_as {
            if let Some(done) = self.done.as_mut() {
                give_back(done);
            }
            self.done_as = placement;
        }
        let placed = match self.done.as_mut() {
            Some(done) if placement == Mode::Low => place(done, &threads),
            Some(done) if placement == Mode::Abreast => abreast(done, &threads),
            Some(done) if placement == Mode::Slower => slower_processors().map_or(0, |at| keep(done, &threads, at)),
            Some(done) => {
                give_back(done);
                0
            }
            None => 0,
        };
        if let Some(sampler) = &mut self.sampler {
            sampler.report(&threads, read);
        }
        if minute {
            minute_pass(&threads);
        }
        placed
    }
}

fn place(done: &mut HashMap<u32, Option<i32>>, threads: &[u32]) -> usize {
    done.retain(|t, _| threads.contains(t));
    let processors = chosen_processors(allowed_mask());
    let sets = cpu_set_ids(&processors);
    let mut now = 0;
    for &thread in threads {
        if done.contains_key(&thread) {
            continue;
        }
        if let Some(before) = set(thread, Some(windows_sys::Win32::System::Threading::THREAD_PRIORITY_IDLE), &sets) {
            done.insert(thread, Some(before));
            now += 1;
        }
    }
    if now > 0 {
        let before = SET.fetch_add(now as u64, Relaxed);
        if before == 0 {
            tracing::info!(
                target: "coroq_gpu::host",
                threads = now,
                processors = ?processors,
                cpu_sets = ?sets,
                "driver background threads: {now} threads named \"{PREFIX} N\" set to the idle priority and to the \
                 logical processors {processors:?}, {} (COROQ_DRIVER_BG_THREADS=low; off by default leaves them as they are; \
                 COROQ_DRIVER_BG_CORES=0 takes the last logical processors as they come)",
                if cores_apart() { "one per core" } else { "the last ones" }
            );
        } else {
            tracing::debug!(target: "coroq_gpu::host", threads = now, "driver background threads: more set");
        }
    }
    now
}

fn abreast(done: &mut HashMap<u32, Option<i32>>, threads: &[u32]) -> usize {
    use windows_sys::Win32::System::Threading::THREAD_PRIORITY_NORMAL;
    done.retain(|t, _| threads.contains(t));
    let mut now = 0;
    for &thread in threads {
        if done.contains_key(&thread) {
            continue;
        }
        if let Some(before) = set(thread, Some(THREAD_PRIORITY_NORMAL), &[]) {
            done.insert(thread, Some(before));
            now += 1;
        }
    }
    if now > 0 && SET.fetch_add(now as u64, Relaxed) == 0 {
        tracing::info!(
            target: coroq_base::logging::PRECOMPILE,
            threads = now,
            "precompile: at every thread, the driver's own compiles in the background go beside the workers instead of \
             behind them, so that few are left to wait for at the end ({ABREAST}=0: at the idle priority, as before)"
        );
    }
    now
}

fn keep(done: &mut HashMap<u32, Option<i32>>, threads: &[u32], at: &Slower) -> usize {
    done.retain(|t, _| threads.contains(t));
    let mut now = 0;
    for &thread in threads {
        if !done.contains_key(&thread) && set(thread, None, &at.sets).is_some() {
            done.insert(thread, None);
            now += 1;
        }
    }
    if now > 0 && SET.fetch_add(now as u64, Relaxed) == 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            threads = now,
            processors = ?at.processors,
            cpu_sets = ?at.sets,
            "driver background threads: {now} threads named \"{PREFIX} N\" kept on the slower logical processors {:?}, \
             their priority as it was (COROQ_DRIVER_BG_THREADS=slower; off by default leaves them as they are)",
            at.processors
        );
    }
    now
}

pub(crate) fn ticks_of_each(known: Option<Vec<u32>>) -> Vec<(u32, u64)> {
    let threads = known.unwrap_or_else(our_threads);
    threads.into_iter().filter_map(|id| Some((id, load::read(id)?.ticks()))).collect()
}

fn allowed_mask() -> usize {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};
    let (mut process, mut system) = (0usize, 0usize);
    if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) } != 0 { process } else { 0 }
}

#[derive(Clone, Copy)]
struct Logical {
    id: u32,
    logical: u32,
    core: u8,
}

fn in_first_group(set: &CpuSet) -> Option<u32> {
    (set.Group == 0).then(|| u32::from(set.LogicalProcessorIndex))
}

fn cpu_set_ids(processors: &[u32]) -> Vec<u32> {
    cpu_sets()
        .iter()
        .filter(|s| processors.contains(&s.logical))
        .map(|s| s.id)
        .collect()
}

fn cpu_sets() -> &'static [Logical] {
    static SETS: OnceLock<Vec<Logical>> = OnceLock::new();
    SETS.get_or_init(read_cpu_sets)
}

fn read_cpu_sets() -> Vec<Logical> {
    use windows_sys::Win32::System::SystemInformation::{
        CpuSetInformation, GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
    };
    let mut length = 0u32;
    unsafe { GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut length, std::ptr::null_mut(), 0) };
    if length == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
    if unsafe {
        GetSystemCpuSetInformation(buffer.as_mut_ptr().cast(), length, &mut length, std::ptr::null_mut(), 0)
    } == 0
    {
        return Vec::new();
    }
    let bytes = buffer.as_ptr().cast::<u8>();
    let mut sets = Vec::new();
    let mut at = 0usize;
    while at + size_of::<u32>() * 2 <= length as usize {
        let entry = unsafe { &*bytes.add(at).cast::<SYSTEM_CPU_SET_INFORMATION>() };
        if entry.Size == 0 {
            break;
        }
        if entry.Type == CpuSetInformation {
            let set = unsafe { entry.Anonymous.CpuSet };
            if let Some(logical) = in_first_group(&set) {
                sets.push(Logical { id: set.Id, logical, core: set.CoreIndex });
            }
        }
        at += entry.Size as usize;
    }
    sets
}

fn set(thread: u32, priority: Option<i32>, sets: &[u32]) -> Option<i32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetThreadPriority, OpenThread, SetThreadPriority, SetThreadSelectedCpuSets, THREAD_PRIORITY_NORMAL,
        THREAD_QUERY_LIMITED_INFORMATION, THREAD_SET_LIMITED_INFORMATION,
    };
    unsafe {
        let handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION | THREAD_SET_LIMITED_INFORMATION, 0, thread);
        if handle.is_null() {
            return None;
        }
        let before = is_background(&name(handle)).then(|| match GetThreadPriority(handle) {
            i32::MAX => THREAD_PRIORITY_NORMAL,
            p => p,
        });
        if before.is_some() {
            if let Some(priority) = priority {
                SetThreadPriority(handle, priority);
            }
            if !sets.is_empty() {
                SetThreadSelectedCpuSets(handle, sets.as_ptr(), sets.len() as u32);
            }
        }
        CloseHandle(handle);
        before
    }
}

fn give_back(done: &mut HashMap<u32, Option<i32>>) -> usize {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenThread, SetThreadPriority, SetThreadSelectedCpuSets, THREAD_SET_LIMITED_INFORMATION,
    };
    let mut given = 0;
    for (&thread, &before) in done.iter() {
        unsafe {
            let handle = OpenThread(THREAD_SET_LIMITED_INFORMATION, 0, thread);
            if handle.is_null() {
                continue;
            }
            if let Some(before) = before {
                SetThreadPriority(handle, before);
            }
            SetThreadSelectedCpuSets(handle, std::ptr::null(), 0);
            CloseHandle(handle);
        }
        given += 1;
    }
    done.clear();
    if given > 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            threads = given,
            "driver background threads: {given} given back their priority and processors"
        );
    }
    given
}

pub(crate) fn this_thread_name() -> String {
    unsafe { name(windows_sys::Win32::System::Threading::GetCurrentThread()) }
}

unsafe fn name(handle: windows_sys::Win32::Foundation::HANDLE) -> String {
    use windows_sys::Win32::System::Threading::GetThreadDescription;
    let mut text: *mut u16 = std::ptr::null_mut();
    unsafe {
        if GetThreadDescription(handle, &mut text) < 0 || text.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *text.add(n) != 0 && n < 256 {
            n += 1;
        }
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        windows_sys::Win32::Foundation::LocalFree(text.cast());
        name
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Mode, Slower, Watch, abreast_of, give_back, keep, last_cores, last_processors, load, mode_of, placement_in, possible,
    };
    use std::collections::HashMap;

    #[test]
    fn the_driver_threads_are_left_as_they_are_unless_asked_low() {
        assert!(mode_of(None) == Mode::Off);
        assert!(mode_of(Some("")) == Mode::Off);
        assert!(mode_of(Some("off")) == Mode::Off);
        assert!(mode_of(Some(" LOW ")) == Mode::Low);
        assert!(mode_of(Some("1")) == Mode::Low);
        assert!(mode_of(Some(" Slower ")) == Mode::Slower);
    }

    #[test]
    fn slower_is_off_where_no_processor_is_and_the_others_do_not_ask() {
        assert!(possible(Mode::Slower, || true) == Mode::Slower);
        assert!(possible(Mode::Slower, || false) == Mode::Off);
        for mode in [Mode::Low, Mode::Off, Mode::Abreast] {
            assert!(possible(mode, || unreachable!()) == mode);
        }
        for (mode, places) in [(Mode::Low, true), (Mode::Slower, true), (Mode::Off, false)] {
            assert_eq!(Watch::new(mode, true).expect("a watch").done.is_some(), places);
        }
        assert!(Watch::new(Mode::Off, false).is_none());
    }

    #[test]
    fn the_drivers_threads_kept_on_some_processors_keep_their_own_priority() {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetCurrentThreadId, GetThreadPriority, GetThreadSelectedCpuSets, SetThreadPriority,
            THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_IDLE,
        };
        let (tell, told) = std::sync::mpsc::channel();
        let (look, looked) = std::sync::mpsc::channel::<(i32, std::sync::mpsc::Sender<(i32, Vec<u32>)>)>();
        let driver = std::thread::Builder::new()
            .name(format!("{} 8", super::PREFIX))
            .spawn(move || {
                let me = unsafe { GetCurrentThread() };
                unsafe { SetThreadPriority(me, THREAD_PRIORITY_IDLE) };
                tell.send(unsafe { GetCurrentThreadId() }).unwrap();
                while let Ok((next, answer)) = looked.recv() {
                    let (mut sets, mut count) = (vec![0u32; 256], 0u32);
                    assert!(unsafe { GetThreadSelectedCpuSets(me, sets.as_mut_ptr(), 256, &mut count) } != 0);
                    sets.truncate(count as usize);
                    sets.sort_unstable();
                    answer.send((unsafe { GetThreadPriority(me) }, sets)).unwrap();
                    unsafe { SetThreadPriority(me, next) };
                }
            })
            .unwrap();
        let thread = told.recv().unwrap();
        let seen_then = |next: i32| {
            let (answer, answered) = std::sync::mpsc::channel();
            look.send((next, answer)).unwrap();
            answered.recv().unwrap()
        };
        let mut sets: Vec<u32> = super::cpu_sets().iter().take(2).map(|set| set.id).collect();
        sets.sort_unstable();
        assert!(!sets.is_empty());
        let at = Slower { processors: vec![0, 1], sets: sets.clone() };
        let (mut done, other) = (HashMap::new(), unsafe { GetCurrentThreadId() });
        assert_eq!(keep(&mut done, &[thread, other], &at), 1);
        assert_eq!(seen_then(THREAD_PRIORITY_BELOW_NORMAL), (THREAD_PRIORITY_IDLE, sets));
        assert_eq!(keep(&mut done, &[thread, other], &at), 0);
        assert_eq!(give_back(&mut done), 1);
        assert_eq!(seen_then(THREAD_PRIORITY_IDLE), (THREAD_PRIORITY_BELOW_NORMAL, Vec::new()));
        drop(look);
        driver.join().unwrap();
    }

    #[test]
    fn the_threads_of_the_pc_are_listed_only_when_something_reads_them() {
        let watch = |placed: bool, sampled: bool| Watch {
            done: placed.then(HashMap::new),
            done_as: Mode::Off,
            sampler: sampled.then(load::Sampler::default),
        };
        let listed = |mut watch: Watch, placement: Mode, minute: bool| {
            let mut asked = 0;
            let list = || {
                asked += 1;
                Vec::new()
            };
            assert_eq!(watch.pass(placement, minute, list, |_| None), 0);
            asked
        };
        assert_eq!(listed(watch(false, false), Mode::Off, false), 0);
        assert_eq!(listed(watch(true, false), Mode::Off, false), 0);
        assert_eq!(listed(watch(false, false), Mode::Off, true), 1);
        assert_eq!(listed(watch(false, true), Mode::Off, false), 1);
        for placement in [Mode::Low, Mode::Slower, Mode::Abreast] {
            assert_eq!(listed(watch(true, false), placement, false), 1);
            assert_eq!(listed(watch(true, true), placement, true), 1);
        }
    }

    #[test]
    fn a_preparation_at_every_thread_puts_the_driver_beside_the_workers_and_a_discreet_one_never() {
        let at = |quiet, own, every_thread: bool| placement_in(quiet, own, Mode::Off, move || every_thread);
        assert!(at(false, Mode::Off, true) == Mode::Abreast);
        assert!(at(false, Mode::Off, false) == Mode::Off);
        assert!(at(false, Mode::Low, true) == Mode::Low);
        assert!(at(true, Mode::Off, true) == Mode::Off);
        assert!(placement_in(true, Mode::Off, Mode::Low, || true) == Mode::Low);
        assert!(abreast_of(Some(" 1 ")) && !abreast_of(None) && !abreast_of(Some("0")));
    }

    #[test]
    fn the_drivers_threads_go_up_and_get_their_priority_back() {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetCurrentThreadId, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_IDLE,
            THREAD_PRIORITY_NORMAL,
        };
        let (tell, told) = std::sync::mpsc::channel();
        let (end, ended) = std::sync::mpsc::channel::<()>();
        let (look, looked) = std::sync::mpsc::channel::<std::sync::mpsc::Sender<i32>>();
        let driver = std::thread::Builder::new()
            .name(format!("{} 7", super::PREFIX))
            .spawn(move || {
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE) };
                tell.send(unsafe { GetCurrentThreadId() }).unwrap();
                while let Ok(answer) = looked.recv() {
                    answer.send(unsafe { GetThreadPriority(GetCurrentThread()) }).unwrap();
                }
                let _ = ended.recv();
            })
            .unwrap();
        let thread = told.recv().unwrap();
        let priority = || {
            let (answer, answered) = std::sync::mpsc::channel();
            look.send(answer).unwrap();
            answered.recv().unwrap()
        };
        let mut watch = Watch { done: Some(HashMap::new()), done_as: Mode::Low, sampler: None };
        let other = unsafe { GetCurrentThreadId() };
        assert_eq!(watch.pass(Mode::Abreast, false, || vec![thread, other], |_| None), 1);
        assert_eq!(priority(), THREAD_PRIORITY_NORMAL);
        assert_eq!(watch.pass(Mode::Abreast, false, || vec![thread, other], |_| None), 0);
        assert_eq!(watch.pass(Mode::Off, false, Vec::new, |_| None), 0);
        assert_eq!(priority(), THREAD_PRIORITY_IDLE);
        drop((look, end));
        driver.join().unwrap();
    }

    #[test]
    fn the_two_threads_go_to_two_cores_not_to_one_core_twice() {
        let cores: Vec<(u32, u8)> = (0..32).map(|i| (i, (i / 2) as u8)).collect();
        assert_eq!(last_processors(u32::MAX as usize), vec![31, 30]);
        assert_eq!(last_cores(u32::MAX as usize, &cores), vec![31, 29]);
        let plain: Vec<(u32, u8)> = (0..8).map(|i| (i, i as u8)).collect();
        assert_eq!(last_cores(0xff, &plain), vec![7, 6]);
        assert_eq!(last_cores(0b11, &cores), vec![1]);
        assert_eq!(last_cores(0xff, &[]), vec![7, 6]);
    }
}
