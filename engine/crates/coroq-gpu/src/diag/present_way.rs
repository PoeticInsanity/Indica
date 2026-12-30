// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard};

use windows::Win32::Graphics::Dxgi::{IDXGISwapChain_Vtbl, IDXGISwapChain3};
use windows::core::Interface;
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
    GetModuleHandleExW,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const SWITCH: &str = "COROQ_PRESENT_WAY";

const TOLD_MOST: u32 = 8;
const JUMPS_MOST: usize = 8;

type Code = [u8; 16];

static OFF: LazyLock<bool> = LazyLock::new(|| std::env::var(SWITCH).is_ok_and(|v| v.trim() == "0"));
static SEEN: AtomicU64 = AtomicU64::new(0);
static SAID: AtomicU64 = AtomicU64::new(0);
static TOLD: AtomicU32 = AtomicU32::new(0);
static TAKER: Taker = Taker::new();

#[derive(Clone, Copy)]
struct Way {
    release: usize,
    present: usize,
    resize: usize,
}

impl Way {
    fn mark(self, first: u64) -> u64 {
        [self.release, self.present, self.resize].iter().fold(first, |mark, &at| mark.rotate_left(17) ^ at as u64)
    }
}

pub(crate) fn look(chain: &IDXGISwapChain3) {
    if *OFF {
        return;
    }
    let calls: &IDXGISwapChain_Vtbl = &chain.vtable().base__.base__.base__;
    let way = Way {
        release: calls.base__.base__.base__.Release as usize,
        present: calls.Present as usize,
        resize: calls.ResizeBuffers as usize,
    };
    let first = code_at(way.present).map_or(0, |code| u64::from_le_bytes(std::array::from_fn(|i| code[i])));
    if !settled(way.mark(first), &SEEN, &SAID) {
        return;
    }
    let nth = TOLD.fetch_add(1, Relaxed) + 1;
    if nth > TOLD_MOST {
        return;
    }
    let thread = std::thread::Builder::new().name("coroq-present-way".into());
    let names = move || {
        let files = files(way);
        TAKER.learns(nth, taker_of(&files, super::overlays::file_version));
        tracing::info!("{}", words(&files));
    };
    if let Err(e) = thread.spawn(names) {
        tracing::warn!(error = %e, "present: the files on its way are not named");
    }
}

pub(crate) fn taken() -> bool {
    TAKER.taken.load(Relaxed)
}

pub(crate) fn taker() -> Option<String> {
    TAKER.last().1.clone()
}

pub(crate) fn told() -> String {
    taker().unwrap_or_else(|| if *OFF { "not looked for".to_owned() } else { "none seen".to_owned() })
}

struct Taker {
    taken: AtomicBool,
    last: Mutex<(u32, Option<String>)>,
}

impl Taker {
    const fn new() -> Taker {
        Taker { taken: AtomicBool::new(false), last: Mutex::new((0, None)) }
    }

    fn last(&self) -> MutexGuard<'_, (u32, Option<String>)> {
        self.last.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn learns(&self, nth: u32, taker: Option<String>) {
        let mut last = self.last();
        if nth > last.0 {
            self.taken.store(taker.is_some(), Relaxed);
            *last = (nth, taker);
        }
    }
}

fn settled(mark: u64, seen: &AtomicU64, said: &AtomicU64) -> bool {
    let holds = seen.swap(mark, Relaxed) == mark;
    if !holds || said.load(Relaxed) == mark {
        return false;
    }
    said.store(mark, Relaxed);
    true
}

type Files = [Option<String>; 3];

fn files(way: Way) -> Files {
    [way.release, way.present, way.resize].map(|at| file_of(landing(at, code_at)))
}

fn taker_of([own, present, _]: &Files, version_of: impl Fn(&str) -> Option<String>) -> Option<String> {
    (present != own).then(|| {
        present.as_deref().map_or_else(|| "code that is in no file".to_owned(), |path| named(path, version_of(path)))
    })
}

fn named(path: &str, version: Option<String>) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    format!("{name} {}", version.as_deref().unwrap_or("without a version"))
}

fn words([own, present, resize]: &Files) -> String {
    let calls = [("Present", present.clone()), ("ResizeBuffers", resize.clone())];
    text(own.as_deref(), &calls, super::overlays::file_version)
}

fn text(own: Option<&str>, calls: &[(&str, Option<String>)], version_of: impl Fn(&str) -> Option<String>) -> String {
    let file = |path: Option<&str>| {
        let Some(path) = path else { return "code that is in no file".to_owned() };
        format!("{} ({path})", named(path, version_of(path)))
    };
    let others: Vec<String> = calls
        .iter()
        .filter(|(_, path)| path.as_deref() != own)
        .map(|(call, path)| format!("{call} by {}", file(path.as_deref())))
        .collect();
    if others.is_empty() {
        return format!("present: the window's pictures go straight to {}", file(own));
    }
    let own = file(own);
    format!("present: another program's file takes the window's pictures before {own}: {}", others.join(", "))
}

fn landing(from: usize, read: impl Fn(usize) -> Option<Code>) -> usize {
    let mut at = from;
    for _ in 0..JUMPS_MOST {
        let Some(next) = read(at).and_then(|code| jump(at, &code, &read)) else { break };
        at = next;
    }
    at
}

fn jump(at: usize, code: &Code, read: impl Fn(usize) -> Option<Code>) -> Option<usize> {
    let after = |length: usize, by: i32| at.wrapping_add(length).wrapping_add_signed(by as isize);
    let word = |bytes: &[u8]| bytes.first_chunk().map(|&b| u64::from_le_bytes(b) as usize);
    let kept_at = |slot: usize| read(slot).and_then(|bytes| word(&bytes));
    match *code {
        [0xE9, a, b, c, d, ..] => Some(after(5, i32::from_le_bytes([a, b, c, d]))),
        [0xEB, by, ..] => Some(after(2, i32::from(by.cast_signed()))),
        [0xFF, 0x25, a, b, c, d, ..] => kept_at(after(6, i32::from_le_bytes([a, b, c, d]))),
        [0x48, 0xFF, 0x25, a, b, c, d, ..] => kept_at(after(7, i32::from_le_bytes([a, b, c, d]))),
        [0x48, 0xB8, .., 0xFF, 0xE0, _, _, _, _]
        | [0x49, 0xBA, .., 0x41, 0xFF, 0xE2, _, _, _]
        | [0x49, 0xBB, .., 0x41, 0xFF, 0xE3, _, _, _] => word(&code[2..]),
        _ => None,
    }
}

fn code_at(at: usize) -> Option<Code> {
    let (mut code, mut read) = (Code::default(), 0);
    let (into, length) = (code.as_mut_ptr().cast(), size_of::<Code>());
    let done = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, into, length, &raw mut read) };
    (done != 0 && read == length).then_some(code)
}

fn file_of(at: usize) -> Option<String> {
    const HOW: u32 = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let (mut module, mut path) = (std::ptr::null_mut(), [0u16; 1024]);
    if unsafe { GetModuleHandleExW(HOW, at as *const u16, &raw mut module) } == 0 {
        return None;
    }
    let length = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) } as usize;
    (length > 0).then(|| String::from_utf16_lossy(&path[..length.min(path.len())]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DXGI: &str = r"C:\Windows\System32\dxgi.dll";
    const DRAWER: &str = r"C:\Game\plugins\drawer.dll";

    fn told(present: Option<&str>, resize: Option<&str>) -> String {
        let [present, resize] = [present, resize].map(|path| path.map(str::to_owned));
        let version = |path: &str| (path == DRAWER).then(|| "0.9.8.0".to_owned());
        text(Some(DXGI), &[("Present", present), ("ResizeBuffers", resize)], version)
    }

    #[test]
    fn a_file_that_takes_the_pictures_is_named_with_its_version_and_what_it_takes() {
        let straight = told(Some(DXGI), Some(DXGI));
        assert!(straight.ends_with(&format!("go straight to dxgi.dll without a version ({DXGI})")), "{straight}");
        let taken = told(Some(DRAWER), Some(DXGI));
        assert!(taken.contains("another program's file takes the window's pictures before dxgi.dll"), "{taken}");
        assert!(taken.ends_with(&format!("): Present by drawer.dll 0.9.8.0 ({DRAWER})")), "{taken}");
        let both = told(None, Some(DRAWER));
        assert!(both.contains("Present by code that is in no file, ResizeBuffers by drawer.dll 0.9.8.0"), "{both}");
    }

    #[test]
    fn only_a_file_that_takes_present_draws_on_the_images() {
        let version = |path: &str| (path == DRAWER).then(|| "0.9.8.0".to_owned());
        let taker = |present: Option<&str>, resize: &str| {
            taker_of(&[Some(DXGI.to_owned()), present.map(str::to_owned), Some(resize.to_owned())], version)
        };
        assert_eq!(taker(Some(DXGI), DXGI), None);
        assert_eq!(taker(Some(DXGI), DRAWER), None, "it only learns the window's size");
        assert_eq!(taker(Some(DRAWER), DXGI).as_deref(), Some("drawer.dll 0.9.8.0"));
        assert_eq!(taker(None, DXGI).as_deref(), Some("code that is in no file"));
        assert_eq!(taker_of(&[None, None, None], version), None, "nothing is known");
    }

    #[test]
    fn a_way_seen_first_and_told_last_does_not_undo_the_one_seen_after_it() {
        for [first, second] in [[None, Some("drawer.dll 0.9.8.0")], [Some("drawer.dll 0.9.8.0"), None]] {
            let (taker, (over, ends)) = (Taker::new(), std::sync::mpsc::channel());
            std::thread::scope(|scope| {
                let taker = &taker;
                scope.spawn(move || {
                    ends.recv().expect("the second one is told");
                    taker.learns(1, first.map(str::to_owned));
                });
                scope.spawn(move || {
                    taker.learns(2, second.map(str::to_owned));
                    over.send(()).expect("the first one waits");
                });
            });
            assert_eq!(taker.last().1.as_deref(), second);
            assert_eq!(taker.taken.load(Relaxed), second.is_some());
            taker.learns(3, first.map(str::to_owned));
            assert_eq!(taker.last().1.as_deref(), first, "the next one is heard");
        }
    }

    fn at(bytes: &[u8]) -> Option<Code> {
        let mut code = Code::default();
        code[..bytes.len()].copy_from_slice(bytes);
        Some(code)
    }

    fn far(start: [u8; 2], end: &[u8]) -> Option<Code> {
        at(&[&start[..], &0x7_0000_1000_u64.to_le_bytes(), end].concat())
    }

    fn memory(from: usize) -> Option<Code> {
        match from {
            0x1000 => at(&[0xE9, 0xFB, 0x0F, 0, 0]),
            0x2000 => at(&[0xFF, 0x25, 0, 0, 0, 0]),
            0x2006 => at(&0x3000_u64.to_le_bytes()),
            0x3000 => at(&[0xEB, 0x0E]),
            0x3010 => at(&[0x48, 0xFF, 0x25, 0xF1, 0xFF, 0xFF, 0xFF]),
            0x3008 => at(&0x4000_u64.to_le_bytes()),
            0x4000 => at(&[0x48, 0x89, 0x5C, 0x24, 0x08]),
            0x5000 => far([0x48, 0xB8], &[0xFF, 0xE0]),
            0x6000 => far([0x49, 0xBA], &[0x41, 0xFF, 0xE2]),
            0x7000 => far([0x49, 0xBB], &[0x41, 0xFF, 0xE3]),
            0x8000 => at(&[0xEB, 0xFE]),
            0x9000 => at(&[0xFF, 0x25, 0, 0, 0, 0]),
            _ => None,
        }
    }

    #[test]
    fn a_jump_written_over_a_function_is_followed_to_the_code_that_runs() {
        assert_eq!(landing(0x1000, memory), 0x4000, "through a relay that holds an address, backwards and forwards");
        assert_eq!(landing(0x4000, memory), 0x4000, "a function nobody wrote over");
        for from in [0x5000, 0x6000, 0x7000] {
            assert_eq!(landing(from, memory), 0x7_0000_1000, "{from:#x}");
        }
        assert_eq!(landing(0x8000, memory), 0x8000, "a jump to itself ends all the same");
        assert_eq!(landing(0x9000, memory), 0x9000, "an address nothing can read");
    }

    #[test]
    fn a_way_is_told_once_it_holds_for_two_pictures_and_again_when_it_changes() {
        let (seen, said) = (AtomicU64::new(0), AtomicU64::new(0));
        let looks = [7, 7, 7, 9, 7, 9, 9, 9].map(|mark| settled(mark, &seen, &said));
        assert_eq!(looks, [false, true, false, false, false, false, true, false]);
        let way = Way { release: 0x10, present: 0x20, resize: 0x30 };
        let others = [Way { release: 0x11, ..way }, Way { present: 0x21, ..way }, Way { resize: 0x31, ..way }];
        assert_ne!(way.mark(1), way.mark(2), "the function's first bytes");
        assert!(others.iter().all(|other| other.mark(1) != way.mark(1)), "one of its addresses");
    }

    #[test]
    fn the_files_of_this_program_and_of_windows_are_told_apart() {
        let ours = settled as fn(u64, &AtomicU64, &AtomicU64) -> bool as usize;
        let system: unsafe extern "system" fn() -> u32 = windows_sys::Win32::System::Threading::GetCurrentProcessId;
        let taken = words(&files(Way { release: ours, present: system as usize, resize: ours })).to_lowercase();
        assert!(taken.contains("present by kernel") && !taken.contains("resizebuffers"), "{taken}");
        let program = std::env::current_exe().expect("this program's file");
        let name = program.file_name().and_then(|name| name.to_str()).expect("its name");
        let straight = words(&files(Way { release: ours, present: ours, resize: ours }));
        assert!(straight.contains(&format!("go straight to {name} ")), "{straight}");
    }
}
