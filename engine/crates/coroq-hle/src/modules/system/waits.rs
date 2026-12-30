// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(non_snake_case)]

use crate::{HleModule, hle_export, runtime};
use coroq_gpu::diag::{frame_chain, turns::Turns};
use std::sync::LazyLock;
use std::time::Instant;
use windows_sys::Win32::Foundation::{HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading;

mod pages;
mod precise;
mod probe;
pub(crate) mod spin_floor;

const ASKING: &str = "COROQ_WAIT_SPIN_US";
static TURNS: Turns = Turns::of(ASKING);

static BUDGET: LazyLock<probe::Budget> = LazyLock::new(|| {
    let value = std::env::var(ASKING).unwrap_or_default();
    probe::Budget::of(value.trim(), coroq_gpu::platform::processors::usable)
});

#[inline]
fn asking_us() -> u32 {
    BUDGET.us(|| TURNS.turn())
}

#[unsafe(naked)]
extern "system" fn Sleep(_ms: u32) {
    core::arch::naked_asm!("mov rdx, [rsp]", "jmp {from}", from = sym sleep_for_caller)
}

extern "system" fn sleep_for_caller(ms: u32, caller: usize) {
    let slept = frame_chain::mark();
    let place = runtime::main_image()
        .and_then(|base| caller.checked_sub(base))
        .unwrap_or(0);
    let no_page = pages::none_free(place).then(Instant::now);
    coroq_gpu::diag::frame_waits::time_guest_sleep(place, ms, || {
        if !precise::wanted(place, ms) || !precise::sleep(ms) {
            unsafe { Threading::Sleep(ms) }
        }
    });
    match no_page {
        Some(from) => {
            frame_chain::passed(slept, frame_chain::Kind::NoPage);
            pages::slept(from.elapsed());
        }
        None => frame_chain::passed(slept, frame_chain::Kind::Sleep),
    }
}

#[inline]
fn chained(handle: HANDLE, wait: impl FnOnce() -> u32) -> u32 {
    let from = frame_chain::mark();
    let result = wait();
    match result {
        WAIT_TIMEOUT => frame_chain::passed(from, frame_chain::Kind::Sleep),
        _ => frame_chain::waited(from, handle as u64),
    }
    result
}

extern "system" fn WaitForSingleObject(handle: HANDLE, ms: u32) -> u32 {
    chained(handle, || {
        probe::wait(asking_us(), ms, false, |timeout| unsafe {
            Threading::WaitForSingleObject(handle, timeout)
        })
    })
}

extern "system" fn WaitForSingleObjectEx(handle: HANDLE, ms: u32, alertable: i32) -> u32 {
    chained(handle, || {
        probe::wait(asking_us(), ms, alertable != 0, |timeout| unsafe {
            Threading::WaitForSingleObjectEx(handle, timeout, alertable)
        })
    })
}

extern "system" fn SetEvent(handle: HANDLE) -> i32 {
    frame_chain::wakes(handle as u64);
    unsafe { Threading::SetEvent(handle) }
}

extern "system" fn ReleaseSemaphore(handle: HANDLE, count: i32, before: *mut i32) -> i32 {
    frame_chain::wakes(handle as u64);
    unsafe { Threading::ReleaseSemaphore(handle, count, before) }
}

fn imports(asks: bool, wakers: bool) -> HleModule {
    let mut exports = vec![hle_export!(Sleep)];
    if asks || wakers {
        exports.extend([
            hle_export!(WaitForSingleObject),
            hle_export!(WaitForSingleObjectEx),
        ]);
    }
    if wakers {
        exports.extend([hle_export!(SetEvent), hle_export!(ReleaseSemaphore)]);
    }
    HleModule {
        name: "waits",
        dlls: &["kernel32.dll", "kernelbase.dll", "api-ms-win-core-synch-*"],
        exports,
    }
}

pub(crate) fn module() -> HleModule {
    spin_floor::configure();
    tracing::info!(
        on = *precise::AUDIO_PACER,
        "guest Sleep: the audio pacer's short sleeps on a high-resolution timer (COROQ_AUDIO_PACER_HIRES: on unless 0)"
    );
    if *precise::SHORT_SLEEPS {
        tracing::info!("guest Sleep: every Sleep(1) and Sleep(2) on a high-resolution timer (COROQ_SHORT_SLEEP_HIRES=1)");
    }
    let asks = BUDGET.ever(TURNS.takes_turns());
    if asks {
        coroq_gpu::diag::guest_waits::enable();
        tracing::info!(
            budget = ?*BUDGET,
            "guest single-object waits: probed for the first number of microseconds before blocking \
             (COROQ_WAIT_SPIN_US=0: native waits), or for each one in turn (COROQ_TURNS=COROQ_WAIT_SPIN_US:16f; \
             COROQ_WAIT_SPIN_US=0/5/10/50 compares four, one number compares it with the usual one)"
        );
    } else {
        tracing::info!(
            "guest single-object waits: native imports (COROQ_WAIT_SPIN_US is 0, or unset on fewer than {} logical processors)",
            probe::ROOM_FROM
        );
    }
    imports(asks, frame_chain::on())
}
