// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use super::super::Context;
use super::builds::{LOADER, Programs, UPSCALER};
use super::kept::{self, Blob};
use super::{Model, PINNED, Pinned};

const INTERFACE: usize = 0x08;
const MAKE_PROGRAM: usize = 0x70;
const DROP_PROGRAM: usize = 0x78;
const SEND_JOBS: usize = 0x88;
const NOT_MADE: i32 = 0x8000_000D_u32 as i32;

type MakeProgram = unsafe extern "C" fn(*mut c_void, *mut Blob, *const c_void, u32, *mut c_void) -> i32;
type SendJobs = unsafe extern "C" fn(*mut c_void, *mut c_void, u32) -> i32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::presentation::upscale) enum Refusal {
    ByDriver(i32),
    NotReady,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::presentation::upscale) enum Turn {
    Draws,
    DrawsWhatIsReady,
    MakesReady,
}

thread_local! {
    static REFUSED: Cell<Option<Refusal>> = const { Cell::new(None) };
    static TURN: Cell<Turn> = const { Cell::new(Turn::Draws) };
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
    if unsafe { kept::give(blob, description, made) } {
        return 0;
    }
    if TURN.get() == Turn::DrawsWhatIsReady {
        unsafe { refuse(interface, Refusal::NotReady) };
        return NOT_MADE;
    }
    #[cfg(test)]
    MADE_HERE.set(MADE_HERE.get() + 1);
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
        unsafe { refuse(interface, Refusal::ByDriver(result)) };
    } else if TURN.get() == Turn::MakesReady {
        unsafe { kept::keep(blob, description, made) };
    }
    result
}

unsafe fn refuse(interface: *mut c_void, why: Refusal) {
    REFUSED.set(REFUSED.get().or(Some(why)));
    unsafe { interface.byte_add(DROP_PROGRAM).cast::<usize>().write(keep_program as *const () as usize) };
}

unsafe extern "C" fn keep_program(_interface: *mut c_void, _program: *mut c_void, _effect: u32) -> i32 {
    0
}

unsafe extern "C" fn send_jobs(interface: *mut c_void, list: *mut c_void, effect: u32) -> i32 {
    if REFUSED.get().is_some() || TURN.get() == Turn::MakesReady {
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

pub(in crate::presentation::upscale) fn watched<R>(turn: Turn, call: impl FnOnce() -> R) -> (R, Option<Refusal>) {
    REFUSED.set(None);
    TURN.set(turn);
    let result = call();
    TURN.set(Turn::Draws);
    (result, REFUSED.take())
}

#[cfg(test)]
static SENT: AtomicU32 = AtomicU32::new(0);

#[cfg(test)]
thread_local! {
    static MADE_HERE: Cell<u32> = const { Cell::new(0) };
}

#[cfg(test)]
pub(in crate::presentation::upscale) fn made_here() -> u32 {
    MADE_HERE.get()
}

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
        let refuses = || REFUSED.set(Some(Refusal::ByDriver(7)));
        assert_eq!(watched(Turn::Draws, refuses).1, Some(Refusal::ByDriver(7)));
        assert_eq!(watched(Turn::MakesReady, || (3, TURN.get())), ((3, Turn::MakesReady), None), "the call before is forgotten");
        assert_eq!((REFUSED.get(), TURN.get()), (None, Turn::Draws));
    }

    #[test]
    fn nothing_is_sent_once_a_program_was_refused_nor_while_they_are_made_ready() {
        let sends = || unsafe { send_jobs(std::ptr::null_mut(), std::ptr::null_mut(), 0) };
        let refused = || {
            REFUSED.set(Some(Refusal::NotReady));
            sends()
        };
        let before = sent();
        assert_eq!(watched(Turn::Draws, refused), (0, Some(Refusal::NotReady)));
        assert_eq!(watched(Turn::MakesReady, sends), (0, None));
        assert_eq!(sent(), before);
    }

    #[test]
    fn a_program_nobody_made_is_not_made_while_the_title_draws() {
        let (code, description, mut made) = ([7u8; 32], [0usize; 0xB8 / 8], [0usize; 16]);
        let mut blob = Blob { data: code.as_ptr(), size: code.len() as u32 };
        let mut interface = [0usize; SEND_JOBS / 8 + 1];
        let made_before = made_here();
        let make = || unsafe {
            make_program(interface.as_mut_ptr().cast(), &mut blob, description.as_ptr().cast(), 1, made.as_mut_ptr().cast())
        };
        assert_eq!(watched(Turn::DrawsWhatIsReady, make), (NOT_MADE, Some(Refusal::NotReady)));
        assert_eq!(interface[DROP_PROGRAM / 8], keep_program as *const () as usize, "its context lets go of none twice");
        assert_eq!((made, made_here()), ([0; 16], made_before));
    }
}
