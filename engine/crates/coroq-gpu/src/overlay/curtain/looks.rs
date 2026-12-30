// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::{Look, read};

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_CURTAIN_LOOK_LATER";
const BESIDE: &str = "COROQ_CURTAIN_LOOK_GENERATES";
const PAUSE: Duration = Duration::from_millis(1);
const MOST: Duration = Duration::from_secs(2);

type Sent = (Look, u64);

static READER: Mutex<Option<Sender<Sent>>> = Mutex::new(None);
static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static NO_READER: AtomicBool = AtomicBool::new(false);

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "world curtain: the picture it looks at under the loading card is read {} ({SWITCH}=0: at once, as before)",
            if on {
                "by a thread of its own once the card has written it, the game goes on meanwhile"
            } else {
                "at once, the image waits for all the card has in hand"
            }
        );
        on
    })
}

pub(crate) fn later() -> bool {
    on() && !NO_READER.load(Ordering::Relaxed)
}

fn beside_generation() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var(BESIDE).ok().as_deref());
        tracing::info!(
            on,
            "world curtain: when it looks at a picture under the loading card, the generator that presents by itself (DLSS \
             through Streamline, XeSS, AMD's swap chain) {} ({BESIDE})",
            if on { "goes on" } else { "is off for that present, as before" }
        );
        on
    })
}

const fn stops_when(later: bool, another_generates: bool, beside: bool) -> bool {
    !(later && another_generates && beside)
}

pub(crate) fn stops_generation(another_generates: bool) -> bool {
    stops_when(later(), another_generates, beside_generation())
}

pub(super) fn in_flight() -> bool {
    IN_FLIGHT.load(Ordering::Acquire)
}

fn reader() -> MutexGuard<'static, Option<Sender<Sent>>> {
    READER.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn sent(look: Look, submission: u64) {
    if submission == 0 {
        return read(&look);
    }
    let mut reader = reader();
    if reader.is_none() {
        *reader = start();
    }
    IN_FLIGHT.store(true, Ordering::Release);
    if reader.as_ref().is_none_or(|r| r.send((look, submission)).is_err()) {
        *reader = None;
        NO_READER.store(true, Ordering::Relaxed);
        IN_FLIGHT.store(false, Ordering::Release);
    }
}

pub(super) fn over() {
    *reader() = None;
}

fn start() -> Option<Sender<Sent>> {
    let (send, receive) = channel();
    std::thread::Builder::new()
        .name("coroq-curtain-look".into())
        .spawn(move || follow(&receive))
        .map_err(|e| tracing::warn!(error = %e, "world curtain: no thread to read its looks; they are read at once"))
        .ok()?;
    Some(send)
}

fn follow(sent: &Receiver<Sent>) {
    while let Ok((look, submission)) = sent.recv() {
        if comes(submission, MOST, crate::host::finished) {
            read(&look);
        } else {
            std::mem::forget(look);
        }
        IN_FLIGHT.store(false, Ordering::Release);
    }
}

fn comes(submission: u64, most: Duration, finished: impl Fn() -> u64) -> bool {
    let until = Instant::now() + most;
    while finished() < submission {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(PAUSE);
    }
    true
}
