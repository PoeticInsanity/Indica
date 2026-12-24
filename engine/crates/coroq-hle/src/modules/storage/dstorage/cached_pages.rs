// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::OnceCell;
use std::sync::OnceLock;

use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetThreadInformation, MEMORY_PRIORITY, MEMORY_PRIORITY_INFORMATION, MEMORY_PRIORITY_NORMAL,
    MEMORY_PRIORITY_VERY_LOW, SetThreadInformation, ThreadMemoryPriority,
};

const UNDER_GIB: u64 = 24;

fn asked_for(value: Option<&str>, ram_gib: Option<u64>) -> bool {
    match value.map(str::trim) {
        Some("1") => true,
        Some("auto") => ram_gib.is_some_and(|gib| gib < UNDER_GIB),
        _ => false,
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let ram_gib = super::physical_gib();
        let on = asked_for(std::env::var("COROQ_READS_LEAVE_FIRST").ok().as_deref(), ram_gib);
        tracing::info!(
            on,
            ram_gib,
            "dstorage: what is read of the title's archives waits in Windows' file cache {} the title's own pages \
             (COROQ_READS_LEAVE_FIRST: 1, always; auto, under {UNDER_GIB} GB of memory; unset or 0: never)",
            if on { "as the first to go when memory runs short, before" } else { "beside" }
        );
        on
    })
}

fn set(priority: MEMORY_PRIORITY) -> bool {
    let told = MEMORY_PRIORITY_INFORMATION { MemoryPriority: priority };
    let size = size_of_val(&told) as u32;
    unsafe { SetThreadInformation(GetCurrentThread(), ThreadMemoryPriority, (&raw const told).cast(), size) != 0 }
}

fn own() -> MEMORY_PRIORITY {
    thread_local! {
        static OWN: OnceCell<MEMORY_PRIORITY> = const { OnceCell::new() };
    }
    OWN.with(|own| {
        *own.get_or_init(|| {
            let mut told = MEMORY_PRIORITY_INFORMATION { MemoryPriority: MEMORY_PRIORITY_NORMAL };
            let size = size_of_val(&told) as u32;
            unsafe { GetThreadInformation(GetCurrentThread(), ThreadMemoryPriority, (&raw mut told).cast(), size) };
            told.MemoryPriority
        })
    })
}

struct Behind(MEMORY_PRIORITY);

impl Behind {
    fn new() -> Option<Self> {
        let own = own();
        (own > MEMORY_PRIORITY_VERY_LOW && set(MEMORY_PRIORITY_VERY_LOW)).then_some(Self(own))
    }
}

impl Drop for Behind {
    fn drop(&mut self) {
        set(self.0);
    }
}

fn leaving_first<R>(on: bool, read: impl FnOnce() -> R) -> R {
    let _behind = if on { Behind::new() } else { None };
    read()
}

pub(super) fn leave_first<R>(read: impl FnOnce() -> R) -> R {
    leaving_first(on(), read)
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Threading::MEMORY_PRIORITY_MEDIUM;

    use super::*;

    fn now() -> MEMORY_PRIORITY {
        let mut told = MEMORY_PRIORITY_INFORMATION { MemoryPriority: 0 };
        let size = size_of_val(&told) as u32;
        let at = (&raw mut told).cast();
        assert_ne!(unsafe { GetThreadInformation(GetCurrentThread(), ThreadMemoryPriority, at, size) }, 0);
        told.MemoryPriority
    }

    #[test]
    fn a_thread_has_its_own_priority_back_even_when_the_read_fails() {
        assert_eq!(now(), MEMORY_PRIORITY_NORMAL);
        assert_eq!([true, false].map(|on| leaving_first(on, now)), [MEMORY_PRIORITY_VERY_LOW, MEMORY_PRIORITY_NORMAL]);
        assert_eq!(now(), MEMORY_PRIORITY_NORMAL);
        assert_eq!(leaving_first(true, || Err::<(), _>(now())), Err(MEMORY_PRIORITY_VERY_LOW));
        assert_eq!(now(), MEMORY_PRIORITY_NORMAL);
        assert!(std::panic::catch_unwind(|| leaving_first::<()>(true, || panic!("a read that panics"))).is_err());
        assert_eq!(now(), MEMORY_PRIORITY_NORMAL);
        let other = std::thread::spawn(|| {
            assert!(set(MEMORY_PRIORITY_MEDIUM));
            assert_eq!(leaving_first(true, now), MEMORY_PRIORITY_VERY_LOW);
            let medium = now();
            assert!(set(MEMORY_PRIORITY_VERY_LOW));
            (medium, now())
        });
        assert_eq!(other.join().unwrap(), (MEMORY_PRIORITY_MEDIUM, MEMORY_PRIORITY_VERY_LOW));
        let began = std::time::Instant::now();
        (0..10_000).for_each(|_| drop(Behind::new()));
        println!("lowered and given back in {:.0} ns", began.elapsed().as_nanos() as f64 / 1e4);
    }

    #[test]
    fn only_a_pc_short_of_memory_takes_it_by_itself() {
        for (ram, short) in [(Some(16), true), (Some(23), true), (Some(24), false), (Some(64), false), (None, false)] {
            assert_eq!(asked_for(Some("auto"), ram), short, "{ram:?}");
            assert!(asked_for(Some(" 1 "), ram) && !asked_for(None, ram) && !asked_for(Some("0"), ram));
        }
    }
}
