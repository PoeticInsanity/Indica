// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass, GetProcessInformation, IDLE_PRIORITY_CLASS,
    MEMORY_PRIORITY_INFORMATION, MEMORY_PRIORITY_LOW, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED as SPEED, PROCESS_POWER_THROTTLING_STATE, ProcessMemoryPriority,
    ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
};

const SWITCH: &str = "COROQ_PREP_BEHIND";
const CLOCK_SWITCH: &str = "COROQ_PREP_FULL_CLOCK";
const DISK_PRIORITY: i32 = 33;

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn NtQueryInformationProcess(process: HANDLE, class: i32, to: *mut c_void, len: u32, got: *mut u32) -> i32;
    fn NtSetInformationProcess(process: HANDLE, class: i32, from: *const c_void, len: u32) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    class: u32,
    memory: u32,
    disk: u32,
}

const BEHIND: Place = Place { class: BELOW_NORMAL_PRIORITY_CLASS, memory: MEMORY_PRIORITY_LOW, disk: 1 };

fn rank(class: u32) -> u32 {
    match class {
        IDLE_PRIORITY_CLASS => 0,
        BELOW_NORMAL_PRIORITY_CLASS => 1,
        _ => 2,
    }
}

impl Place {
    fn of(process: HANDLE) -> Self {
        let mut memory = MEMORY_PRIORITY_INFORMATION { MemoryPriority: u32::MAX };
        let mut disk = u32::MAX;
        unsafe {
            GetProcessInformation(
                process,
                ProcessMemoryPriority,
                (&raw mut memory).cast(),
                size_of_val(&memory) as u32,
            );
            NtQueryInformationProcess(process, DISK_PRIORITY, (&raw mut disk).cast(), 4, std::ptr::null_mut());
            Self { class: GetPriorityClass(process), memory: memory.MemoryPriority, disk }
        }
    }

    fn now() -> Self {
        Self::of(unsafe { GetCurrentProcess() })
    }

    fn at_most(self, most: Self) -> Self {
        Self {
            class: if rank(self.class) < rank(most.class) { self.class } else { most.class },
            memory: self.memory.min(most.memory),
            disk: self.disk.min(most.disk),
        }
    }

    fn take(self) -> bool {
        let memory = MEMORY_PRIORITY_INFORMATION { MemoryPriority: self.memory };
        unsafe {
            let me = GetCurrentProcess();
            let class = SetPriorityClass(me, self.class) != 0;
            let len = size_of_val(&memory) as u32;
            let memory = SetProcessInformation(me, ProcessMemoryPriority, (&raw const memory).cast(), len) != 0;
            let disk = NtSetInformationProcess(me, DISK_PRIORITY, (&raw const self.disk).cast(), 4) >= 0;
            class && memory && disk
        }
    }
}

fn enabled(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked(std::env::var(SWITCH).ok().as_deref()))
}

pub(crate) fn behind_the_others() -> String {
    if !on() {
        return format!("at the priorities it was started with ({SWITCH}=1: behind the PC's other programs)");
    }
    let taken = Place::now().at_most(BEHIND).take();
    format!(
        "behind the PC's other programs, with every process it starts: below-normal priority, low memory and disk \
         priorities, taken {taken} ({SWITCH}=1)"
    )
}

pub(super) fn back_behind_the_others() -> bool {
    on() && BEHIND.take()
}

pub(super) fn full_speed(background: bool) -> String {
    if background || !enabled(std::env::var(CLOCK_SWITCH).ok().as_deref()) {
        return format!("the processor's speed left to Windows {}", throttle(0, 0));
    }
    format!("the processor's full speed asked {} ({CLOCK_SWITCH}=0: left to Windows)", throttle(SPEED, 0))
}

pub(super) fn power_saved() -> String {
    format!("power throttling on {}", throttle(SPEED, SPEED))
}

fn throttle(control: u32, state: u32) -> bool {
    let asked = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: control,
        StateMask: state,
    };
    let len = size_of_val(&asked) as u32;
    unsafe { SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, (&raw const asked).cast(), len) != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, HIGH_PRIORITY_CLASS, MEMORY_PRIORITY_NORMAL, NORMAL_PRIORITY_CLASS,
    };

    const USUAL: Place = Place { class: NORMAL_PRIORITY_CLASS, memory: MEMORY_PRIORITY_NORMAL, disk: 2 };

    #[test]
    fn a_preparation_never_goes_up() {
        let idle = Place { class: IDLE_PRIORITY_CLASS, ..USUAL };
        assert_eq!(USUAL.at_most(BEHIND), BEHIND);
        assert_eq!(Place { class: HIGH_PRIORITY_CLASS, ..USUAL }.at_most(BEHIND), BEHIND);
        assert_eq!(BEHIND.at_most(BEHIND), BEHIND);
        assert_eq!(idle.at_most(BEHIND), Place { class: IDLE_PRIORITY_CLASS, ..BEHIND });
    }

    #[test]
    fn only_0_leaves_the_speed_to_windows() {
        assert!(enabled(None) && enabled(Some("1")) && enabled(Some("")));
        assert!(!enabled(Some("0")) && !enabled(Some(" 0 ")));
    }

    #[test]
    fn only_1_puts_a_preparation_behind_the_others() {
        assert!(asked(Some("1")) && asked(Some(" 1 ")));
        assert!(!asked(None) && !asked(Some("0")) && !asked(Some("")));
    }

    #[test]
    fn what_a_preparation_starts_is_behind_too() {
        let before = Place::now();
        assert!(BEHIND.take());
        assert_eq!(Place::now(), BEHIND);
        let started = std::process::Command::new("ping.exe")
            .args(["-n", "20", "127.0.0.1"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        let mut child = started.unwrap();
        let passed_on = Place::of(child.as_raw_handle());
        child.kill().unwrap();
        child.wait().unwrap();
        before.take();
        assert_eq!(passed_on, BEHIND);
        assert_eq!(Place::now(), before);
    }

    #[test]
    fn a_preparation_asks_for_the_full_speed_and_leaves_it_at_low_intensity() {
        let throttled = || {
            let mut seen = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ..Default::default()
            };
            let len = size_of_val(&seen) as u32;
            let me = unsafe { GetCurrentProcess() };
            assert_ne!(unsafe { GetProcessInformation(me, ProcessPowerThrottling, (&raw mut seen).cast(), len) }, 0);
            (seen.ControlMask & SPEED, seen.StateMask & SPEED)
        };
        full_speed(false);
        assert_eq!(throttled(), (SPEED, 0));
        power_saved();
        assert_eq!(throttled(), (SPEED, SPEED));
        full_speed(true);
        assert_eq!(throttled(), (0, 0));
    }
}
