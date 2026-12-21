// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard, OnceLock};

const SWITCH: &str = "COROQ_WARM_RELEASE_TURN";
const AFFECTED: u32 = 61_074;

static TURN: Mutex<()> = Mutex::new(());
static ON: OnceLock<bool> = OnceLock::new();

fn driver_number(umd: u64) -> u32 {
    (((umd >> 16) & 0xffff) % 10 * 10_000 + (umd & 0xffff)) as u32
}

fn applies(nvidia: Option<u32>, value: Option<&str>) -> bool {
    match value.map(str::trim) {
        Some("0") => false,
        Some("1") => nvidia.is_some(),
        _ => nvidia == Some(AFFECTED),
    }
}

fn on() -> bool {
    if let Some(on) = ON.get() {
        return *on;
    }
    let Some(host) = crate::host::made() else { return false };
    let Some(adapter) = host.adapter.as_ref() else { return *ON.get_or_init(|| false) };
    let nvidia = unsafe { adapter.GetDesc1() }
        .ok()
        .filter(|desc| desc.VendorId == super::super::vendor_profile::NVIDIA)
        .and_then(|_| crate::host::driver_version())
        .map(driver_number);
    *ON.get_or_init(|| {
        let on = applies(nvidia, std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            driver = nvidia,
            "pipelines: an unclaimed pipeline is released apart from Present (NVIDIA 610.74; {SWITCH}=0 off, 1 on every \
             NVIDIA driver)"
        );
        on
    })
}

fn take() -> Option<MutexGuard<'static, ()>> {
    on().then(|| TURN.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn around<R>(call: impl FnOnce() -> R) -> R {
    let _turn = take();
    call()
}

pub(crate) fn release<T>(value: T) {
    let _turn = take();
    drop(value);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_610_74_takes_the_turn_unless_told() {
        assert_eq!(driver_number(0x0020_0000_0010_0432), AFFECTED);
        for driver in [None, Some(61_073), Some(61_075), Some(59_186)] {
            assert!(!applies(driver, None));
        }
        assert!(applies(Some(AFFECTED), None));
        assert!(applies(Some(AFFECTED), Some("auto")));
        assert!(!applies(Some(AFFECTED), Some(" 0 ")));
        assert!(applies(Some(61_075), Some("1")));
        assert!(!applies(None, Some("1")));
    }
}
