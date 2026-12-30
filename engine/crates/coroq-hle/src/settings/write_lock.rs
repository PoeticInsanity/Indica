// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

pub(super) const NAME: &str = r"Local\IndicaSettingsWrite";

pub(super) const WAIT: Duration = Duration::from_millis(2000);

const FOR_A_CHOICE: Duration = Duration::from_millis(100);

static LATER: LazyLock<bool> = LazyLock::new(|| std::env::var("COROQ_SETTINGS_LATER").map_or(true, |v| v.trim() != "0"));

#[cfg(test)]
pub(super) static AS_PLAYED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn patience() -> Duration {
    #[cfg(test)]
    if !AS_PLAYED.load(std::sync::atomic::Ordering::Relaxed) {
        return WAIT;
    }
    FOR_A_CHOICE
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Taken {
    Held,
    Abandoned,
    TimedOut,
    Failed,
}

fn taken_of(wait: u32) -> Taken {
    match wait {
        WAIT_OBJECT_0 => Taken::Held,
        WAIT_ABANDONED => Taken::Abandoned,
        WAIT_TIMEOUT => Taken::TimedOut,
        _ => Taken::Failed,
    }
}

pub(super) struct Held {
    handle: HANDLE,
    owned: bool,
}

impl Drop for Held {
    fn drop(&mut self) {
        if self.handle.is_null() {
            return;
        }
        unsafe {
            if self.owned {
                ReleaseMutex(self.handle);
            }
            CloseHandle(self.handle);
        }
    }
}

fn name() -> String {
    if cfg!(test) { format!("{NAME}-{}", std::process::id()) } else { NAME.to_owned() }
}

pub(super) fn hold(wait: Duration, file: &Path) -> Held {
    let (held, taken) = wait_for(&name(), wait, file);
    if taken == Taken::TimedOut {
        tracing::warn!(
            "settings: another program holds the write lock {} after {} ms; {} written without it",
            name(),
            wait.as_millis(),
            file.display()
        );
    }
    held
}

pub(super) fn hold_within(wait: Duration, file: &Path) -> Option<Held> {
    let (held, taken) = wait_for(&name(), wait, file);
    (taken != Taken::TimedOut).then_some(held)
}

pub(super) fn for_a_choice(file: &Path) -> Option<Held> {
    if *LATER { hold_within(patience(), file) } else { Some(hold(WAIT, file)) }
}

fn wait_for(name: &str, wait: Duration, file: &Path) -> (Held, Taken) {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    if handle.is_null() {
        tracing::warn!(
            "settings: the write lock {name} could not be made ({}); {} written without it",
            std::io::Error::last_os_error(),
            file.display()
        );
        return (Held { handle, owned: false }, Taken::Failed);
    }
    let ms = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX);
    let taken = taken_of(unsafe { WaitForSingleObject(handle, ms) });
    match taken {
        Taken::Held | Taken::TimedOut => {}
        Taken::Abandoned => tracing::info!(
            "settings: the write lock {name} was left by a program closed while it wrote; taken for {}",
            file.display()
        ),
        Taken::Failed => tracing::warn!(
            "settings: the wait for the write lock {name} failed ({}); {} written without it",
            std::io::Error::last_os_error(),
            file.display()
        ),
    }
    (Held { handle, owned: matches!(taken, Taken::Held | Taken::Abandoned) }, taken)
}
