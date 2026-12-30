// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::title_has;

#[cfg(test)]
mod tests;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_SOUND_EFFECT_GUARD";

pub(super) const DETACH: usize = 0x7_ACD0;
const DETACH_BYTES: [u8; 44] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x83, 0xFA, 0x23, 0x7F, 0x79, 0x48, 0x63, 0xFA, 0x48, 0x89, 0xCE, 0x48, 0x8B,
    0x8C, 0xF9, 0x08, 0x05, 0x00, 0x00, 0x48, 0x85, 0xC9, 0x74, 0x66, 0x45, 0x84, 0xC0, 0x74, 0x4A, 0x48, 0x8B, 0x01,
    0xFF, 0x50, 0x20, 0x84, 0xC0, 0x74,
];
pub(super) const ATTACH: usize = 0x7_BAA0;
const ATTACH_BYTES: [u8; 38] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x83, 0xFA, 0x23, 0x7F, 0x6A, 0x4C, 0x89, 0xC6, 0x4D, 0x85,
    0xC0, 0x74, 0x62, 0x80, 0x7C, 0x24, 0x70, 0x00, 0x89, 0xD3, 0x48, 0x89, 0xCF, 0x74, 0x41, 0x8B, 0x05, 0x64, 0xD0,
];
const ATTACH_FOR_GOOD: usize = 0x196_B920;
const ATTACH_FOR_GOOD_BYTES: [u8; 23] = [
    0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38, 0x83, 0xB9, 0xCC, 0x07, 0x00, 0x00, 0x00, 0x75, 0x31, 0x8B, 0x05,
    0xF5, 0xD1, 0x49, 0x05,
];
const PAST_THE_THREAD_S_BLOCK: usize = ATTACH_FOR_GOOD + 0x20;
const PAST_THE_THREAD_S_BLOCK_BYTES: [u8; 44] = [
    0x49, 0x8B, 0x04, 0xC2, 0x80, 0xB8, 0x08, 0x00, 0x00, 0x00, 0x00, 0x74, 0x1F, 0x44, 0x89, 0xC8, 0x4C, 0x8D, 0x4C,
    0x24, 0x30, 0xC6, 0x44, 0x24, 0x20, 0x01, 0x49, 0x89, 0x01, 0xE8, 0x3E, 0x01, 0x71, 0xFE, 0x90, 0x48, 0x83, 0xC4,
    0x38, 0x5B, 0x5D, 0x5F, 0x5E, 0xC3,
];
const KNOWN: [(usize, &[u8]); 4] = [
    (DETACH, &DETACH_BYTES),
    (ATTACH, &ATTACH_BYTES),
    (ATTACH_FOR_GOOD, &ATTACH_FOR_GOOD_BYTES),
    (PAST_THE_THREAD_S_BLOCK, &PAST_THE_THREAD_S_BLOCK_BYTES),
];

pub(super) const PLACES: usize = 36;
pub(super) const EFFECTS: usize = 0x508;

static DETACH_BODY: AtomicUsize = AtomicUsize::new(0);
static ATTACH_BODY: AtomicUsize = AtomicUsize::new(0);
static ATTACH_FOR_GOOD_BODY: AtomicUsize = AtomicUsize::new(0);

static EFFECTS_ALIVE: Effects = Effects::new();
static LASTING_KEPT: AtomicU64 = AtomicU64::new(0);
static DEAD_LEFT_OUT: AtomicU64 = AtomicU64::new(0);

struct Effects(Mutex<Alive>);

struct Alive {
    lasting: BTreeSet<usize>,
    aside: BTreeSet<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LetGo {
    Freed,
    SetAside,
    KeptAlive,
}

impl Effects {
    const fn new() -> Self {
        Effects(Mutex::new(Alive { lasting: BTreeSet::new(), aside: BTreeSet::new() }))
    }

    fn held(&self) -> MutexGuard<'_, Alive> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lasts(&self, effect: usize) {
        self.held().lasting.insert(effect);
    }

    fn let_go(&self, effect: usize, frees: bool) -> LetGo {
        let mut alive = self.held();
        match (frees, alive.lasting.contains(&effect)) {
            (true, true) => LetGo::KeptAlive,
            (true, false) => LetGo::Freed,
            (false, lasting) => {
                if !lasting {
                    alive.aside.insert(effect);
                }
                LetGo::SetAside
            }
        }
    }

    fn is_alive(&self, effect: usize, begins: bool) -> bool {
        let mut alive = self.held();
        let was_aside = alive.aside.remove(&effect);
        begins || was_aside || alive.lasting.contains(&effect)
    }
}

pub(super) fn kept_and_left_out() -> [u64; 2] {
    [&LASTING_KEPT, &DEAD_LEFT_OUT].map(|times| times.load(Ordering::Relaxed))
}

fn takes_a_digit(before: u64, now: u64) -> bool {
    before.checked_ilog10() != now.checked_ilog10()
}

pub(super) fn told(times: &AtomicU64, text: &str) {
    let now = times.fetch_add(1, Ordering::Relaxed) + 1;
    if takes_a_digit(now - 1, now) {
        tracing::info!("sound: {text}, {now} times since the start");
    }
}

extern "system" fn detaches(bus: usize, place: i32, frees: u8) {
    let held = (0..PLACES as i32).contains(&place).then(|| bus + EFFECTS + 8 * place as usize);
    let effect = held.map_or(0, |at| unsafe { (at as *const usize).read_volatile() });
    let let_go = if effect == 0 { LetGo::Freed } else { EFFECTS_ALIVE.let_go(effect, frees != 0) };
    if let_go == LetGo::KeptAlive {
        told(&LASTING_KEPT, "the title asked to free an effect that a bus keeps for good, and it was kept");
    }
    let detach: extern "system" fn(usize, i32, u8) = unsafe { std::mem::transmute(DETACH_BODY.load(Ordering::Acquire)) };
    detach(bus, place, if let_go == LetGo::KeptAlive { 0 } else { frees });
}

extern "system" fn attaches(bus: usize, place: i32, effect: usize, channels: usize, begins: u8) {
    let alive = effect == 0 || EFFECTS_ALIVE.is_alive(effect, begins != 0);
    if !alive {
        told(&DEAD_LEFT_OUT, "the title put back on a bus an effect that it had freed, and the bus was left without it");
    }
    let attach: extern "system" fn(usize, i32, usize, usize, u8) =
        unsafe { std::mem::transmute(ATTACH_BODY.load(Ordering::Acquire)) };
    attach(bus, place, if alive { effect } else { 0 }, channels, begins);
}

extern "system" fn attaches_for_good(bus: usize, place: i32, effect: usize, channels: u32) {
    if effect != 0 {
        EFFECTS_ALIVE.lasts(effect);
    }
    let attach: extern "system" fn(usize, i32, usize, u32) =
        unsafe { std::mem::transmute(ATTACH_FOR_GOOD_BODY.load(Ordering::Acquire)) };
    attach(bus, place, effect, channels);
}

pub(super) fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN) }?;
    let hooks: [(usize, &[u8], usize, &'static AtomicUsize); 3] = [
        (ATTACH_FOR_GOOD, &ATTACH_FOR_GOOD_BYTES[..8], attaches_for_good as *const () as usize, &ATTACH_FOR_GOOD_BODY),
        (DETACH, &DETACH_BYTES[..6], detaches as *const () as usize, &DETACH_BODY),
        (ATTACH, &ATTACH_BYTES[..5], attaches as *const () as usize, &ATTACH_BODY),
    ];
    for (rva, entry, hook, body) in hooks {
        unsafe { coroq_loader::detour(base + rva, entry, &[], hook, body) }.map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "above 45 images a second the title can free an effect of its sound and still use it, and stop";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("sound: not placed for this build; {WITHOUT}");
    } else if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("sound: {WITHOUT} ({SWITCH}=0)");
    } else if let Err(e) = unsafe { place(base) } {
        tracing::warn!("sound: not placed ({SWITCH}): {e}; {WITHOUT}");
    } else {
        tracing::info!(
            "sound: a bus never loses the effect that lasts, nor takes back one that was freed, at title+{DETACH:#x} \
             ({SWITCH}=0: as the title does)"
        );
    }
}
