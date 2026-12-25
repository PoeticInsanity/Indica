// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::finished;
use crate::diag::hitch::{self, Activity};
use crate::diag::submit_zones::{self, SubmitZone};
use crate::diag::turns::Turns;
use crate::textures::events;

static TURNS: Turns = Turns::of("COROQ_SLOTS_APART");

const UP_TO: usize = 12;

fn switch_on(value: Option<&str>, fast: usize) -> bool {
    match value.map(str::trim) {
        None | Some("") => fast <= UP_TO,
        Some(asked) => matches!(asked, "1" | "on" | "true"),
    }
}

pub(crate) fn slots_shown_apart() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let fast = crate::platform::processors::fast();
        let on = switch_on(std::env::var("COROQ_SLOTS_APART").ok().as_deref(), fast);
        tracing::info!(
            on,
            fast,
            "texture events: the slots whose new texture is on the card are shown {} (COROQ_SLOTS_APART: 1 on, 0 off; \
             without it, on where the fast cores have {UP_TO} logical processors or fewer)",
            if on {
                "by a thread of their own, as soon as the card has finished the work before its copy"
            } else {
                "by the submitting thread, in its next submission"
            }
        );
        on
    }) && TURNS.on()
}

pub(super) fn submission(number: u64) {
    if slots_shown_apart() {
        if events::slots_wait() {
            submit_zones::to(SubmitZone::HeldSlots);
            show(events::due_unshown());
            if finished() + 1 >= number {
                wake();
            }
        }
        return;
    }
    submit_zones::to(SubmitZone::HeldSlots);
    let _alone = alone();
    show(events::due());
    submit_zones::to(SubmitZone::EndedSlots);
    let_go_of_ended_slots();
}

pub(crate) fn landed() {
    if events::slots_wait() && slots_shown_apart() {
        wake();
    }
}

fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(|e| e.into_inner())
}

fn show(due: Vec<u64>) -> u64 {
    if due.is_empty() {
        return 0;
    }
    let (began, slots) = (Instant::now(), due.len() as u64);
    for handle in due {
        crate::submission::descriptor::mirror_now(handle);
        events::tried(handle);
    }
    let micros = began.elapsed().as_micros() as u64;
    events::flips_took(micros);
    hitch::note_timed(Activity::HeldSlots, micros, slots);
    slots
}

fn let_go_of_ended_slots() -> u64 {
    let ended = events::lingered(finished());
    if ended.is_empty() {
        return 0;
    }
    let (began, slots) = (Instant::now(), ended.len() as u64);
    for (handle, hosted) in ended {
        if let Some(texture) = hosted.made()
            && crate::submission::descriptor::unmake_shown(handle, texture)
        {
            crate::submission::slotfree::nulled(
                handle,
                false,
                || "a released texture of the registry".to_string(),
                || "by the end of a linger".to_string(),
            );
            events::nulled();
        }
    }
    hitch::note_timed(Activity::EndedSlots, began.elapsed().as_micros() as u64, slots);
    slots
}

fn a_pass() {
    let _alone = alone();
    let began = Instant::now();
    let slots = show(events::due()) + let_go_of_ended_slots();
    if slots != 0 {
        told(slots, began.elapsed());
    }
}

fn wake() {
    let woken = queue().is_some_and(|queue| !matches!(queue.try_send(()), Err(TrySendError::Disconnected(()))));
    if !woken {
        a_pass();
    }
}

fn queue() -> Option<&'static SyncSender<()>> {
    static QUEUE: OnceLock<Option<SyncSender<()>>> = OnceLock::new();
    QUEUE
        .get_or_init(|| {
            let (wake, woken) = std::sync::mpsc::sync_channel::<()>(1);
            let started = std::thread::Builder::new().name("coroq-slots".to_owned()).spawn(move || {
                before_the_others();
                woken.into_iter().for_each(|()| a_pass());
            });
            match started {
                Ok(_) => Some(wake),
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "texture events: no thread of their own for the slots shown; whoever finds them ready shows them \
                         (COROQ_SLOTS_APART)"
                    );
                    None
                }
            }
        })
        .as_ref()
}

fn before_the_others() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
}

static TOLD: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

#[cfg(test)]
pub(crate) static SHOWN_APART_FOR_TEST: AtomicU64 = AtomicU64::new(0);

fn told(slots: u64, took: Duration) {
    let took = took.as_micros() as u64;
    #[cfg(test)]
    SHOWN_APART_FOR_TEST.fetch_add(slots, Relaxed);
    TOLD[0].fetch_add(1, Relaxed);
    TOLD[1].fetch_add(slots, Relaxed);
    TOLD[2].fetch_add(took, Relaxed);
    TOLD[3].fetch_max(took, Relaxed);
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.is_some_and(|at| at.elapsed() < Duration::from_secs(30)) {
            return;
        }
        *said = Some(Instant::now());
    }
    let [passes, slots, us, longest] = TOLD.each_ref().map(|n| n.swap(0, Relaxed));
    tracing::info!(
        target: "coroq_gpu::host",
        "texture events: {slots} slots shown or let go by a thread of their own since the last line, in {passes} passes, \
         {:.1} ms, the longest {:.2} ms (COROQ_SLOTS_APART)",
        us as f64 / 1e3,
        longest as f64 / 1e3
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_on_where_the_fast_cores_have_twelve_processors_or_fewer_unless_it_is_asked_otherwise() {
        assert_eq!([8, 12, 14, 16, 32].map(|fast| switch_on(None, fast)), [true, true, false, false, false]);
        assert_eq!([12, 32].map(|fast| switch_on(Some(" "), fast)), [true, false]);
        for fast in [12, 32] {
            assert_eq!(["0", "off", "1", " on "].map(|asked| switch_on(Some(asked), fast)), [false, false, true, true]);
        }
    }
}
