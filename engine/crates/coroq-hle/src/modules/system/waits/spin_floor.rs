// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_image::ImportRef;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering::Relaxed};
use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
use windows_sys::Win32::System::Threading::{
    CRITICAL_SECTION, EnterCriticalSection, GetCurrentProcess, GetProcessAffinityMask,
    TryEnterCriticalSection,
};

const UPDATE_RESERVE: u32 = 10;
const RECORDERS: u32 = 8;
const MAX_FLOOR: u32 = 16_384;

static FLOOR: AtomicU32 = AtomicU32::new(0);
static TRACKED: AtomicBool = AtomicBool::new(false);

pub(super) fn configure() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(configure_once);
}

fn configure_once() {
    let Some(raw) = std::env::var_os("COROQ_CS_SPIN_FLOOR") else {
        return;
    };
    let Some(floor) = raw
        .to_str()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|&value| value <= MAX_FLOOR)
    else {
        tracing::warn!(
            value = %raw.to_string_lossy(),
            "COROQ_CS_SPIN_FLOOR takes a whole number from 0 to {MAX_FLOOR}; the title's critical sections are left as they are"
        );
        return;
    };
    if floor == 0 {
        return;
    }
    let floor = coroq_gpu::platform::thread_policy::pause_calibrated_spins(floor);
    FLOOR.store(floor, Relaxed);
    coroq_gpu::platform::thread_policy::phase::enable_run_phases_tracking();
    tracing::info!(
        floor,
        "title critical sections: probed before blocking when the title asked for no spin (COROQ_CS_SPIN_FLOOR)"
    );
}

fn available() -> u32 {
    static AVAILABLE: OnceLock<u32> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let (mut mask, mut system) = (0usize, 0usize);
        if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut mask, &mut system) } == 0 {
            return 0;
        }
        let logical = mask
            .count_ones()
            .min(u32::try_from(crate::modules::system::placement::audio_frame_threads()).unwrap_or(u32::MAX));
        tracing::debug!(
            logical_processors = logical,
            "title critical sections: spin floor headroom counted"
        );
        logical
    })
}

fn allowed(floor: u32, original: u32, available: u32, recorders: u32, render_active: bool) -> u32 {
    let reserve = UPDATE_RESERVE.saturating_add(if render_active { recorders } else { 0 });
    if original <= 1 && available > reserve { floor } else { 0 }
}

fn budget(original: usize) -> u32 {
    let floor = FLOOR.load(Relaxed);
    if floor == 0 || original > 1 {
        return 0;
    }
    let rendering = coroq_gpu::platform::thread_policy::phase::in_run_phases();
    let tracked = TRACKED.load(Relaxed);
    if rendering && !tracked {
        TRACKED.store(true, Relaxed);
    }
    allowed(floor, original as u32, available(), RECORDERS, !tracked || rendering)
}

pub(crate) fn enter_override(dll: &str, symbol: &ImportRef) -> Option<usize> {
    if FLOOR.load(Relaxed) == 0 {
        return None;
    }
    let ImportRef::Name { name, .. } = symbol else {
        return None;
    };
    if name != "EnterCriticalSection" {
        return None;
    }
    let dll = dll.to_ascii_lowercase();
    (matches!(dll.as_str(), "kernel32.dll" | "kernelbase.dll") || dll.starts_with("api-ms-win-core-synch-"))
        .then_some(enter as *const () as usize)
}

unsafe extern "system" fn enter(lock: *mut CRITICAL_SECTION) {
    let original = unsafe { AtomicUsize::from_ptr(&raw mut (*lock).SpinCount).load(Relaxed) };
    let probes = budget(original);
    if probes != 0 {
        let error = unsafe { GetLastError() };
        if unsafe { TryEnterCriticalSection(lock) } != 0 {
            unsafe { SetLastError(error) };
            return;
        }
        let owner = unsafe { AtomicPtr::from_ptr(&raw mut (*lock).OwningThread) };
        for _ in 0..probes {
            if owner.load(Relaxed).is_null() && unsafe { TryEnterCriticalSection(lock) } != 0 {
                unsafe { SetLastError(error) };
                return;
            }
            std::hint::spin_loop();
        }
        unsafe { SetLastError(error) };
    }
    unsafe { EnterCriticalSection(lock) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::{
        DeleteCriticalSection, InitializeCriticalSectionAndSpinCount, LeaveCriticalSection,
    };

    #[test]
    fn the_floor_respects_the_guest_setting_and_the_recorders_headroom() {
        assert_eq!(allowed(1500, 0, 16, 8, false), 1500);
        assert_eq!(allowed(1500, 1, 16, 5, true), 1500);
        assert_eq!(allowed(1500, 0, 16, 6, true), 0);
        assert_eq!(allowed(1500, 0, 10, 1, false), 0);
        assert_eq!(allowed(1500, 2, 24, 8, false), 0);
        assert_eq!(allowed(0, 0, 16, 1, true), 0);
    }

    #[test]
    fn only_a_named_enter_critical_section_of_the_synch_dlls_is_swapped() {
        let enter_by_name = ImportRef::Name { hint: 0, name: "EnterCriticalSection".into() };
        let on = FLOOR.load(Relaxed) != 0;
        assert_eq!(enter_override("KERNEL32.DLL", &enter_by_name).is_some(), on);
        assert_eq!(enter_override("api-ms-win-core-synch-l1-2-0.dll", &enter_by_name).is_some(), on);
        assert!(enter_override("other.dll", &enter_by_name).is_none());
        assert!(enter_override("kernelbase.dll", &ImportRef::Ordinal(1)).is_none());
        let other = ImportRef::Name { hint: 0, name: "LeaveCriticalSection".into() };
        assert!(enter_override("kernel32.dll", &other).is_none());
    }

    #[test]
    fn a_recursive_enter_keeps_the_count_and_the_spin_setting() {
        unsafe {
            let mut lock = CRITICAL_SECTION::default();
            assert_ne!(InitializeCriticalSectionAndSpinCount(&raw mut lock, 0), 0);
            let original = lock.SpinCount;
            enter(&raw mut lock);
            enter(&raw mut lock);
            assert_eq!(lock.RecursionCount, 2);
            assert_eq!(lock.SpinCount, original);
            LeaveCriticalSection(&raw mut lock);
            LeaveCriticalSection(&raw mut lock);
            DeleteCriticalSection(&raw mut lock);
        }
    }
}
