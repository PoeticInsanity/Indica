// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Once, OnceLock};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, STATUS_NO_MORE_ENTRIES, WAIT_TIMEOUT};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetThreadId, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SYNCHRONIZE,
    WaitForSingleObject,
};

pub(crate) type Next = unsafe extern "system" fn(HANDLE, HANDLE, u32, u32, u32, *mut HANDLE) -> i32;

const ASKED: u32 = THREAD_QUERY_LIMITED_INFORMATION | THREAD_SYNCHRONIZE;
const TRIES: usize = 20;

pub(crate) fn next() -> Option<Next> {
    static NEXT: OnceLock<Option<Next>> = OnceLock::new();
    *NEXT.get_or_init(|| unsafe {
        super::proc_address("ntdll.dll", c"NtGetNextThread")
            .map(|f| std::mem::transmute::<*const std::ffi::c_void, Next>(f))
    })
}

pub(crate) fn ids() -> Vec<u32> {
    ids_by(next())
}

fn ids_by(next: Option<Next>) -> Vec<u32> {
    let told = next.and_then(|next| (0..TRIES).find_map(|_| told_by_the_process(next)));
    told.unwrap_or_else(|| {
        static SAID: Once = Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                there = next.is_some(),
                "threads: Windows does not list this process's own threads (NtGetNextThread); they are looked for among \
                 all those of the PC, which takes longer (said once)"
            );
        });
        among_all_of_the_pc()
    })
}

fn told_by_the_process(next: Next) -> Option<Vec<u32>> {
    let (mut ids, mut last) = (Vec::with_capacity(256), std::ptr::null_mut());
    loop {
        let mut thread = std::ptr::null_mut();
        let (status, cut_short) = unsafe {
            let status = next(GetCurrentProcess(), last, ASKED, 0, 0, &mut thread);
            let cut_short = status != 0 && !last.is_null() && WaitForSingleObject(last, 0) != WAIT_TIMEOUT;
            if !last.is_null() {
                CloseHandle(last);
            }
            (status, cut_short)
        };
        if status != 0 {
            return (status == STATUS_NO_MORE_ENTRIES && !cut_short).then_some(ids);
        }
        let id = unsafe { GetThreadId(thread) };
        if id != 0 {
            ids.push(id);
        }
        last = thread;
    }
}

fn among_all_of_the_pc() -> Vec<u32> {
    let mut ids = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return ids;
        }
        let process = GetCurrentProcessId();
        let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..std::mem::zeroed() };
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            if entry.th32OwnerProcessID == process {
                ids.push(entry.th32ThreadID);
            }
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    ids
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::{Barrier, Mutex};

    use windows_sys::Win32::System::Threading::GetCurrentThreadId;

    use super::*;

    #[test]
    fn the_process_tells_all_of_its_threads_while_others_come_and_go() {
        const STAY: usize = 40;
        const LOOKS: usize = 2000;
        let next = next().expect("NtGetNextThread");
        let (over, here, leave) = (&AtomicBool::new(false), &Barrier::new(STAY + 1), &Barrier::new(STAY + 1));
        let stay = &Mutex::new(vec![unsafe { GetCurrentThreadId() }]);
        let (missed, whole, among_all) = std::thread::scope(|threads| {
            for _ in 0..STAY {
                threads.spawn(move || {
                    stay.lock().unwrap().push(unsafe { GetCurrentThreadId() });
                    here.wait();
                    leave.wait();
                });
            }
            threads.spawn(move || {
                while !over.load(SeqCst) {
                    let _ = std::thread::spawn(|| ()).join();
                }
            });
            here.wait();
            let stay = stay.lock().unwrap().clone();
            let missing = |ids: &[u32]| stay.iter().filter(|id| !ids.contains(id)).count();
            let (mut missed, mut whole) = (0, 0);
            for ids in (0..LOOKS).filter_map(|_| told_by_the_process(next)) {
                missed += missing(&ids);
                whole += 1;
            }
            let among_all = missing(&among_all_of_the_pc());
            over.store(true, SeqCst);
            leave.wait();
            (missed, whole, among_all)
        });
        assert_eq!((missed, among_all), (0, 0));
        assert!(whole >= LOOKS / 10, "{whole} whole lists of {LOOKS}");
    }

    #[test]
    fn where_windows_does_not_say_the_threads_are_looked_for_among_all() {
        unsafe extern "system" fn refuses(_: HANDLE, _: HANDLE, _: u32, _: u32, _: u32, _: *mut HANDLE) -> i32 {
            STATUS_NO_MORE_ENTRIES + 1
        }
        assert!(told_by_the_process(refuses).is_none());
        let me = unsafe { GetCurrentThreadId() };
        assert!([Some(refuses as Next), None].into_iter().all(|next| ids_by(next).contains(&me)));
        assert!(ids().contains(&me));
    }
}
