// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use super::super::Context;
use super::builds::{LOADER, Programs, UPSCALER};
use super::{Model, PINNED, Pinned};

const INTERFACE: usize = 0x08;
const MAKE_PROGRAM: usize = 0x70;
const DROP_PROGRAM: usize = 0x78;
const SEND_JOBS: usize = 0x88;

#[repr(C)]
struct Blob {
    data: *const u8,
    size: u32,
}

type MakeProgram = unsafe extern "C" fn(*mut c_void, *mut Blob, *const c_void, u32, *mut c_void) -> i32;
type SendJobs = unsafe extern "C" fn(*mut c_void, *mut c_void, u32) -> i32;

thread_local! {
    static REFUSED: Cell<Option<i32>> = const { Cell::new(None) };
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static BREAKS: AtomicU32 = AtomicU32::new(0);

fn breaks_this_one() -> bool {
    BREAKS.fetch_update(Relaxed, Relaxed, |left| left.checked_sub(1)) == Ok(1)
}

unsafe extern "C" fn make_program(
    interface: *mut c_void,
    blob: *mut Blob,
    description: *const c_void,
    effect: u32,
    made: *mut c_void,
) -> i32 {
    let shipped: MakeProgram = unsafe { std::mem::transmute(BASE.load(Relaxed) + UPSCALER.make_program as usize) };
    let result = if breaks_this_one() {
        let program = unsafe { (*blob).data };
        let broken = vec![0xA5u8; unsafe { (*blob).size } as usize];
        unsafe { (*blob).data = broken.as_ptr() };
        let result = unsafe { shipped(interface, blob, description, effect, made) };
        unsafe { (*blob).data = program };
        result
    } else {
        unsafe { shipped(interface, blob, description, effect, made) }
    };
    if result != 0 {
        REFUSED.set(REFUSED.get().or(Some(result)));
        unsafe { interface.byte_add(DROP_PROGRAM).cast::<usize>().write(keep_program as *const () as usize) };
    }
    result
}

unsafe extern "C" fn keep_program(_interface: *mut c_void, _program: *mut c_void, _effect: u32) -> i32 {
    0
}

unsafe extern "C" fn send_jobs(interface: *mut c_void, list: *mut c_void, effect: u32) -> i32 {
    if REFUSED.get().is_some() {
        return 0;
    }
    #[cfg(test)]
    SENT.fetch_add(1, Relaxed);
    let shipped: SendJobs = unsafe { std::mem::transmute(BASE.load(Relaxed) + UPSCALER.send_jobs as usize) };
    unsafe { shipped(interface, list, effect) }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FSR4_GUARD").ok().is_none_or(|v| v.trim() != "0");
        let broken = std::env::var("COROQ_FSR4_BREAK").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0u32);
        if broken != 0 {
            BREAKS.store(broken, Relaxed);
        }
        tracing::info!(
            on,
            broken,
            "FSR 4: when the driver refuses one of its programs, nothing of it goes to the card and FSR 3.1 takes over \
             (COROQ_FSR4_GUARD: on unless 0; COROQ_FSR4_BREAK=n breaks the n-th program on purpose, to try it)"
        );
        on
    })
}

fn programs_of(provider: usize, pinned: &Pinned) -> Option<Programs> {
    UPSCALER.fsr4.iter().find(|p| pinned.upscaler + p.object as usize == provider).map(|p| p.of)
}

pub(in crate::presentation::upscale) fn watch(context: Context) -> Option<Model> {
    let pinned = PINNED.get()?.as_ref().ok()?;
    let [functions, inner] = unsafe { context.cast::<[usize; 2]>().read() };
    if functions != pinned.loader + LOADER.functions as usize || inner == 0 {
        tracing::warn!("FSR 4: its context does not come from AMD's upscaler of this package: no guard watches it");
        return None;
    }
    let provider = unsafe { (inner as *const usize).read() };
    let Some(programs) = programs_of(provider, pinned) else {
        tracing::info!("FSR 4: the driver's own version runs: no guard watches it");
        return None;
    };
    let model = if programs == Programs::Light { Model::Light } else { Model::Full };
    if on() {
        BASE.store(pinned.upscaler, Relaxed);
        let place = |at: usize| (inner + INTERFACE + at) as *mut usize;
        let shipped = [
            (MAKE_PROGRAM, UPSCALER.make_program),
            (DROP_PROGRAM, UPSCALER.drop_program),
            (SEND_JOBS, UPSCALER.send_jobs),
        ];
        if shipped.iter().all(|&(at, function)| unsafe { place(at).read() } == pinned.upscaler + function as usize) {
            unsafe {
                place(MAKE_PROGRAM).write(make_program as *const () as usize);
                place(SEND_JOBS).write(send_jobs as *const () as usize);
            }
        } else {
            tracing::warn!("FSR 4: its context is not as expected: no guard watches it");
        }
    }
    Some(model)
}

pub(in crate::presentation::upscale) fn watched<R>(call: impl FnOnce() -> R) -> (R, Option<i32>) {
    REFUSED.set(None);
    let result = call();
    (result, REFUSED.take())
}

#[cfg(test)]
static SENT: AtomicU32 = AtomicU32::new(0);

#[cfg(test)]
pub(in crate::presentation::upscale) fn sent() -> u32 {
    SENT.load(Relaxed)
}

#[cfg(test)]
pub(in crate::presentation::upscale) fn break_program(nth: u32) {
    let _ = on();
    BREAKS.store(nth, Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_kept_for_its_own_call_only() {
        let refuses = || REFUSED.set(Some(7));
        assert_eq!(watched(refuses).1, Some(7));
        assert_eq!(watched(|| 3), (3, None), "the call before is forgotten");
        assert_eq!(REFUSED.get(), None);
        assert_eq!(unsafe { send_once_refused() }, 0, "nothing is sent once a program was refused");
    }

    unsafe fn send_once_refused() -> i32 {
        REFUSED.set(Some(7));
        let sent = unsafe { send_jobs(std::ptr::null_mut(), std::ptr::null_mut(), 0) };
        REFUSED.set(None);
        sent
    }
}
