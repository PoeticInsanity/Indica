// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryW};
use windows_sys::core::w;

use super::*;
use crate::cpu_sampler::find_module;

fn this_image(looker: &TitleThreads) -> (usize, usize) {
    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
    let module = find_module(&looker.modules, base as u64).unwrap();
    (module.base, module.end - module.base)
}

fn ready() -> TitleThreads {
    let mut looker = TitleThreads::default();
    looker.read_modules();
    looker
}

#[test]
fn a_thread_that_waits_is_found_where_it_waits() {
    let (go, wait) = channel::<()>();
    let (tell, told) = channel::<u32>();
    let waiting = std::thread::Builder::new()
        .name("stands and waits".to_owned())
        .spawn(move || {
            tell.send(unsafe { GetCurrentThreadId() }).unwrap();
            wait.recv().unwrap();
        })
        .unwrap();
    let id = told.recv().unwrap();
    let looker = ready();
    let image = this_image(&looker);
    let started = Instant::now();
    let found = loop {
        let found = looker.standing_in(image).into_iter().find(|standing| standing.id == id);
        match found {
            Some(found) if !found.outside.is_empty() => break found,
            _ => assert!(started.elapsed() < Duration::from_secs(20)),
        }
    };
    assert_eq!(found.name, "stands and waits");
    assert!(found.outside[0].to_ascii_lowercase().starts_with("ntdll.dll+0x"), "{:?}", found.outside);
    assert!(found.title.len() > 1 && found.title.iter().all(|&rva| rva < image.1), "{:x?}", found.title);
    assert!(looker.standing_in((image.0, 1)).is_empty(), "no thread runs in the image's first byte");
    go.send(()).unwrap();
    waiting.join().unwrap();
}

#[test]
fn a_look_never_waits_for_a_thread_it_stopped() {
    const LOOKS: u32 = 400;
    const STILL: u32 = 1200;
    const BUSY: &str = "in the loader or the heap";
    let turns = Arc::new([const { AtomicU32::new(0) }; 2]);
    let made = Arc::new(AtomicU32::new(0));
    let looks = std::thread::spawn({
        let (turns, made) = (turns.clone(), made.clone());
        move || {
            let looker = ready();
            let image = this_image(&looker);
            let stop = Arc::new(AtomicBool::new(false));
            let busy = [0, 1, 0, 1].map(|kind| {
                let (stop, turns) = (stop.clone(), turns.clone());
                let turn = move || {
                    while !stop.load(Relaxed) {
                        if kind == 0 {
                            let library = unsafe { LoadLibraryW(w!("lz32.dll")) };
                            assert!(!library.is_null());
                            unsafe { FreeLibrary(library) };
                        } else {
                            std::hint::black_box(vec![kind; 1 + turns[1].load(Relaxed) as usize % 5000]);
                        }
                        turns[kind].fetch_add(1, Relaxed);
                    }
                };
                std::thread::Builder::new().name(BUSY.to_owned()).spawn(turn).unwrap()
            });
            let started = Instant::now();
            let mut inside = 0;
            let told = |inside: usize| inside > 0 && turns.iter().all(|turns| turns.load(Relaxed) > 0);
            while made.fetch_add(1, Relaxed) < LOOKS && !(told(inside) && started.elapsed() > Duration::from_secs(10)) {
                let seen = looker.standing_in(image);
                inside += seen.iter().filter(|seen| seen.name == BUSY && !seen.outside.is_empty()).count();
            }
            stop.store(true, Relaxed);
            busy.into_iter().for_each(|thread| thread.join().unwrap());
            assert!(told(inside), "{inside} busy threads were stopped outside this program, {turns:?}");
        }
    });
    let (mut last, mut still) = (0, 0);
    while !looks.is_finished() {
        std::thread::sleep(Duration::from_millis(100));
        let now = made.load(Relaxed);
        still = if now == last { still + 1 } else { 0 };
        last = now;
        assert!(still < STILL, "a look waits for a thread it stopped, after {now} looks and {turns:?}");
    }
    looks.join().unwrap();
}
