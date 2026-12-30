// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Acquire, Ordering::Release};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::jitter_steps::distance;
use super::title_has;

#[cfg(test)]
mod tests;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_SAVE_WAIT";
const CONSOLE: f32 = 30.0;
const MOST_CREDIT: f32 = 2.0;
const SHORT: u32 = 1000;
const OVER_AFTER: Duration = Duration::from_secs(1);

const PICTURES: usize = 0xABB_EF44;
const MOVES_A_CLOCK: usize = 0x222_6040;
const LETS_GO: usize = 0x6B_9940;
const HOLDS_ITS_BYTES: usize = 0x553_47E0;

const ASKS: (usize, [u8; 16]) =
    (0x142_0EEB, [0x8B, 0x05, 0x53, 0xE0, 0x79, 0x09, 0x01, 0xE8, 0x85, 0xED, 0x0F, 0x44, 0xC5, 0x89, 0x46, 0x04]);
const IS_LATE: (usize, [u8; 54]) = (
    0x259_67D0,
    [
        0x56, 0x48, 0x83, 0xEC, 0x20, 0x83, 0x79, 0x04, 0x00, 0x74, 0x23, 0x48, 0x89, 0xCE, 0xE8, 0xFD, 0xDF, 0xF9, 0x02,
        0x84, 0xC0, 0x75, 0x17, 0x8B, 0x05, 0x57, 0x87, 0x62, 0x08, 0x3B, 0x46, 0x04, 0x76, 0x0C, 0x48, 0x89, 0xF1, 0xE8,
        0x46, 0x31, 0x12, 0xFE, 0xB0, 0x01, 0xEB, 0x02, 0x31, 0xC0, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3,
    ],
);
const MOVES_ITS_CLOCKS: (usize, [u8; 18]) = (
    0x222_678A,
    [0x48, 0x8D, 0x0D, 0xD7, 0xCF, 0x71, 0x08, 0xC5, 0xF8, 0x28, 0xCF, 0x41, 0xB1, 0x01, 0xC5, 0x78, 0x29, 0xCA],
);
const READS: [usize; 2] = [ASKS.0 + 2, IS_LATE.0 + 0x19];
const A_PICTURE_PASSES: (usize, [u8; 5]) = (0x222_679C, [0xE8, 0x9F, 0xF8, 0xFF, 0xFF]);
const STILL_WAITS: (usize, [u8; 5]) = (IS_LATE.0 + 0xE, [0xE8, 0xFD, 0xDF, 0xF9, 0x02]);
const GIVES_UP: (usize, [u8; 5]) = (IS_LATE.0 + 0x25, [0xE8, 0x46, 0x31, 0x12, 0xFE]);
const KNOWN: [(usize, &[u8]); 4] = [
    (ASKS.0, &ASKS.1),
    (IS_LATE.0, &IS_LATE.1),
    (MOVES_ITS_CLOCKS.0, &MOVES_ITS_CLOCKS.1),
    (A_PICTURE_PASSES.0, &A_PICTURE_PASSES.1),
];

static TITLE: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicUsize = AtomicUsize::new(0);
static STATE: Mutex<State> = Mutex::new(State::new(Pace::Title));

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pace {
    Title,
    Console,
    Short,
}

struct Wait {
    buffer: usize,
    until: u32,
    began: Instant,
    seen: Instant,
    pictures: u32,
}

impl Wait {
    fn milliseconds(&self) -> u128 {
        self.seen.duration_since(self.began).as_millis()
    }
}

struct State {
    pace: Pace,
    credit: f32,
    waits: Vec<Wait>,
}

impl State {
    const fn new(pace: Pace) -> State {
        State { pace, credit: 1.0, waits: Vec::new() }
    }

    fn a_picture_counts_for(&mut self, seconds: f32) -> u32 {
        if self.pace == Pace::Short {
            return SHORT;
        }
        self.credit = (self.credit + seconds.max(0.0) * CONSOLE).min(MOST_CREDIT);
        let counts = self.credit >= 1.0;
        self.credit -= if counts { 1.0 } else { 0.0 };
        counts.into()
    }

    fn still_waits(&mut self, buffer: usize, until: u32, now: Instant) {
        match self.waits.iter_mut().find(|wait| (wait.buffer, wait.until) == (buffer, until)) {
            Some(wait) => (wait.seen, wait.pictures) = (now, wait.pictures + 1),
            None => self.waits.push(Wait { buffer, until, began: now, seen: now, pictures: 1 }),
        }
    }

    fn gives_up(&mut self, buffer: usize) -> Option<Wait> {
        self.waits.extract_if(.., |wait| wait.buffer == buffer).last()
    }

    fn over(&mut self, now: Instant) -> Vec<Wait> {
        self.waits.extract_if(.., |wait| now.duration_since(wait.seen) > OVER_AFTER).collect()
    }
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

extern "system" fn a_picture_passes(clock: *mut u8, seconds: f32, scale: f32, bounded: u32) {
    let own: extern "system" fn(*mut u8, f32, f32, u32) =
        unsafe { std::mem::transmute(TITLE.load(Acquire) + MOVES_A_CLOCK) };
    own(clock, seconds, scale, bounded);
    let mut state = state();
    let counts = state.a_picture_counts_for(seconds);
    let count = COUNT.load(Acquire) as *mut u32;
    if !count.is_null() {
        unsafe { AtomicU32::from_ptr(count) }.fetch_add(counts, Release);
    }
    if state.waits.is_empty() {
        return;
    }
    for wait in state.over(Instant::now()) {
        tracing::info!(
            "save wait: a save or a photo waited {} ms for its memory, {} of the game's images",
            wait.milliseconds(),
            wait.pictures
        );
    }
}

extern "system" fn still_waits(buffer: *mut u32) -> u8 {
    let own: extern "system" fn(*mut u32) -> u8 = unsafe { std::mem::transmute(TITLE.load(Acquire) + HOLDS_ITS_BYTES) };
    let holds = own(buffer);
    if holds == 0 {
        state().still_waits(buffer as usize, unsafe { buffer.add(1).read() }, Instant::now());
    }
    holds
}

extern "system" fn gives_up(buffer: *mut u32) {
    let own: extern "system" fn(*mut u32) = unsafe { std::mem::transmute(TITLE.load(Acquire) + LETS_GO) };
    if let Some(wait) = state().gives_up(buffer as usize) {
        tracing::warn!(
            "save wait: the game gave up after {} ms, {} of its images, without the streaming memory it asked for: the save \
             or the photo it was writing or reading fails",
            wait.milliseconds(),
            wait.pictures
        );
    }
    own(buffer);
}

fn asked(value: Option<&str>) -> Pace {
    match value.map(str::trim) {
        Some("0") => Pace::Title,
        Some("short") => Pace::Short,
        _ => Pace::Console,
    }
}

unsafe fn read_our_count(base: usize) -> Result<(), String> {
    let ours = coroq_loader::near_data(base + ASKS.0, size_of::<u32>()).map_err(|e| e.to_string())?;
    let aimed = |read: usize| -> Result<_, String> {
        let field = base + read;
        Ok((field, distance(field, base + PICTURES)?, distance(field, ours)?))
    };
    let (asks, is_late) = (aimed(READS[0])?, aimed(READS[1])?);
    COUNT.store(ours, Release);
    unsafe { coroq_loader::patch_all(&[(asks.0, &asks.1, &asks.2), (is_late.0, &is_late.1, &is_late.2)]) }
        .map_err(|e| e.to_string())
}

unsafe fn place(base: usize, pace: Pace) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN) }?;
    TITLE.store(base, Release);
    *state() = State::new(pace);
    let calls = [
        (A_PICTURE_PASSES, a_picture_passes as *const () as usize),
        (STILL_WAITS, still_waits as *const () as usize),
        (GIVES_UP, gives_up as *const () as usize),
    ];
    for ((rva, call), hook) in calls {
        unsafe { coroq_loader::call_site(base + rva, &call, hook) }.map_err(|e| format!("title+{rva:#x}: {e}"))?;
    }
    if pace == Pace::Title { Ok(()) } else { unsafe { read_our_count(base) } }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("save wait: no site for this build: the game counts its own images ({SWITCH})");
        return;
    }
    let pace = asked(std::env::var(SWITCH).ok().as_deref());
    match (unsafe { place(base, pace) }, pace) {
        (Ok(()), Pace::Console) => tracing::info!(
            "save wait: a save or a photo waits up to 3.3 s for its memory, 100 images at the console's {CONSOLE} a second, \
             however fast the game goes ({SWITCH}=0: 100 of the game's images)"
        ),
        (Ok(()), Pace::Title) => tracing::info!(
            "save wait: a save or a photo waits up to 100 of the game's images for its memory, 1 s at 100 a second ({SWITCH}=0)"
        ),
        (Ok(()), Pace::Short) => tracing::warn!(
            "save wait: a save or a photo that does not get its memory within an image fails, for a trial ({SWITCH}=short)"
        ),
        (Err(why), _) => tracing::warn!("save wait: the game counts its own images ({SWITCH}): {why}"),
    }
}
