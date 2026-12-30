// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use coroq_hle::diag::turns::Turns;

use super::sound_effects::{EFFECTS, PLACES, kept_and_left_out, requested, told};
use super::title_has;

mod places;
mod queues;
#[cfg(test)]
mod tests;

use places::{BUS_NUMBER, Places, bus_that_holds};
use queues::{Crossing, Sends, Title, Waits, read};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_SOUND_ORDER";

const SEND: usize = 0x3E_1500;
const SEND_BYTES: [u8; 108] = [
    0x83, 0xF9, 0xFF, 0x74, 0x66, 0x48, 0x8B, 0x05, 0x44, 0x84, 0x70, 0x09, 0x89, 0xC9, 0x48, 0x8B, 0x04, 0xC8, 0x8B,
    0x88, 0xC8, 0x00, 0x00, 0x00, 0x48, 0x63, 0xC9, 0x48, 0x8D, 0x0C, 0x89, 0x4C, 0x8B, 0x04, 0xC8, 0x41, 0x89, 0x50,
    0x2C, 0x8B, 0x90, 0xCC, 0x00, 0x00, 0x00, 0x44, 0x8D, 0x42, 0x01, 0x44, 0x89, 0x80, 0xCC, 0x00, 0x00, 0x00, 0x4C,
    0x8B, 0x04, 0xC8, 0x41, 0x89, 0x50, 0x30, 0x0F, 0xAE, 0xF0, 0x48, 0x8B, 0x0C, 0xC8, 0xC6, 0x41, 0x28, 0x01, 0x8B,
    0x88, 0xC8, 0x00, 0x00, 0x00, 0x89, 0xCA, 0xFF, 0xC2, 0xC1, 0xEA, 0x1F, 0x8D, 0x54, 0x11, 0x01, 0x83, 0xE2, 0xFE,
    0xF7, 0xDA, 0x8D, 0x4C, 0x11, 0x01, 0x89, 0x88, 0xC8, 0x00, 0x00, 0x00, 0xC3,
];
const READ: usize = 0x43A_6B40;
const READ_BYTES: [u8; 64] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x66, 0x83, 0x3D, 0x05, 0x2E, 0x74, 0x05, 0x00,
    0x0F, 0x84, 0xE0, 0x01, 0x00, 0x00, 0x4C, 0x8B, 0x35, 0xF0, 0x2D, 0x74, 0x05, 0x48, 0x89, 0xCE, 0x48, 0x8D, 0x7C,
    0x24, 0x28, 0x49, 0x8B, 0x06, 0x31, 0xC9, 0xBA, 0x00, 0x00, 0x00, 0x00, 0x4C, 0x8B, 0x00, 0x4D, 0x85, 0xC0, 0x74,
    0x07, 0x41, 0x8B, 0x50, 0x30, 0x49, 0x8B,
];
const NEXT: usize = 0x55C_BE40;
const NEXT_BYTES: [u8; 72] = [
    0x44, 0x8B, 0x41, 0x08, 0x48, 0x8B, 0x11, 0x8B, 0x42, 0x18, 0x41, 0x39, 0xC0, 0x73, 0x36, 0x48, 0x8B, 0x11, 0x44,
    0x8B, 0x49, 0x08, 0x48, 0x8B, 0x42, 0x08, 0x46, 0x8B, 0x04, 0x08, 0x41, 0x81, 0xF8, 0x00, 0x00, 0x40, 0x00, 0x72,
    0x1E, 0x41, 0xC1, 0xE8, 0x16, 0x4C, 0x01, 0xC8, 0x45, 0x01, 0xC8, 0x44, 0x89, 0x41, 0x08, 0xFF, 0x41, 0x0C, 0x44,
    0x8B, 0x08, 0x41, 0xF7, 0xD1, 0x41, 0xF6, 0xC1, 0x07, 0x74, 0xC3, 0xC3, 0x31, 0xC0, 0xC3,
];
const CARRY_OUT: usize = 0x4EE_D290;
const CARRY_OUT_BYTES: [u8; 41] = [
    0x8B, 0x02, 0x41, 0x89, 0xC0, 0x41, 0x83, 0xE0, 0x07, 0x75, 0x1E, 0x41, 0xB8, 0x0B, 0x0B, 0x00, 0x00, 0xC4, 0xE2,
    0x38, 0xF7, 0xC0, 0x48, 0x8D, 0x04, 0x40, 0xC1, 0xE0, 0x09, 0x48, 0x03, 0x41, 0x28, 0x48, 0x89, 0xC1, 0xE9, 0x47,
    0x00, 0x00, 0x00,
];
const EMPTY: usize = 0xB_C260;
const EMPTY_BYTES: [u8; 24] = [
    0x85, 0xD2, 0x0F, 0x84, 0x08, 0x00, 0x00, 0x00, 0xC3, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xC7, 0x41, 0x18,
    0x00, 0x00, 0x00, 0x00, 0xC3,
];
const SIGNAL: usize = 0x4DA_A220;
const SIGNAL_BYTES: [u8; 5] = [0xE9, 0x0B, 0xD1, 0x25, 0xFB];
const WAIT: usize = 0x22_50E0;
const WAIT_BYTES: [u8; 40] = [
    0x48, 0x83, 0xEC, 0x28, 0xE8, 0xF7, 0x6A, 0xBA, 0x04, 0x48, 0x85, 0xC0, 0x74, 0x14, 0x48, 0x8B, 0x00, 0xBA, 0xFF,
    0xFF, 0xFF, 0xFF, 0x48, 0x8B, 0x08, 0x48, 0x83, 0xC4, 0x28, 0xE9, 0x0E, 0x00, 0x00, 0x00, 0x90, 0x48, 0x83, 0xC4,
    0x28, 0xC3,
];
const WRITE: usize = 0x527_1650;
const WRITE_BYTES: [u8; 30] = [
    0xB8, 0xF8, 0x07, 0xC0, 0xFF, 0x23, 0x02, 0xC1, 0xE1, 0x0B, 0x81, 0xE1, 0x00, 0xF8, 0x3F, 0x00, 0x8D, 0x44, 0x01,
    0x01, 0x48, 0x89, 0xD1, 0x89, 0x02, 0xE9, 0x22, 0xA5, 0xB5, 0xFF,
];
const SET_ASIDE: usize = 0x83_FE70;
const SET_ASIDE_BYTES: [u8; 68] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x80, 0xB9, 0xD5,
    0x00, 0x00, 0x00, 0x00, 0x0F, 0x85, 0xED, 0x00, 0x00, 0x00, 0x80, 0xBA, 0x0D, 0x08, 0x00, 0x00, 0x00, 0x48, 0x89,
    0xD7, 0x48, 0x89, 0xCE, 0x0F, 0x85, 0xD3, 0x00, 0x00, 0x00, 0x4C, 0x8D, 0x76, 0x10, 0x45, 0x31, 0xFF, 0xBD, 0x01,
    0x00, 0x00, 0x00, 0x4E, 0x8B, 0xA4, 0xFF, 0x08, 0x05, 0x00, 0x00,
];
const KNOWN: [(usize, &[u8]); 9] = [
    (SEND, &SEND_BYTES),
    (READ, &READ_BYTES),
    (NEXT, &NEXT_BYTES),
    (CARRY_OUT, &CARRY_OUT_BYTES),
    (EMPTY, &EMPTY_BYTES),
    (SIGNAL, &SIGNAL_BYTES),
    (WAIT, &WAIT_BYTES),
    (WRITE, &WRITE_BYTES),
    (SET_ASIDE, &SET_ASIDE_BYTES),
];
const NO_QUEUE: u32 = u32::MAX;
const IS_SET_ASIDE: usize = 0xD5;
const LONGEST_WAIT_OF_THE_MAIN_THREAD: Duration = Duration::from_millis(250);
const TOLD_EVERY: Duration = Duration::from_secs(10);
const SHORT_GAP: Duration = Duration::from_millis(2);
const LONG_GAP: Duration = Duration::from_millis(10);
const CROSSINGS_TOLD: u64 = 20;

static BASE: AtomicUsize = AtomicUsize::new(0);
static SEND_BODY: AtomicUsize = AtomicUsize::new(0);
static READ_BODY: AtomicUsize = AtomicUsize::new(0);
static WAIT_BODY: AtomicUsize = AtomicUsize::new(0);
static WRITE_BODY: AtomicUsize = AtomicUsize::new(0);
static SET_ASIDE_BODY: AtomicUsize = AtomicUsize::new(0);

static IN_ORDER: Turns = Turns::of(SWITCH);
static SENDS: Sends = Sends::new();
static WAITS: Waits = Waits::new();
static EFFECT_PLACES: Places = Places::new();
static TOLD: Mutex<Told> = Mutex::new(Told::new());

#[derive(Clone, Copy)]
enum Count {
    Ticks,
    Passed,
    Meeting,
    SameBus,
    Wrong,
    Advanced,
    Waits,
    WaitedMicros,
    Unplayed,
    Begun,
    BegunEarly,
    LastingFreed,
    DeadReturned,
    ShortGaps,
    LongGaps,
}
const COUNTS: usize = Count::LongGaps as usize + 1;
static COUNTED: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

fn count(what: Count, by: u64) -> u64 {
    COUNTED[what as usize].fetch_add(by, Ordering::Relaxed) + by
}

fn counted() -> [u64; COUNTS] {
    let mut counts = std::array::from_fn(|what| COUNTED[what].load(Ordering::Relaxed));
    [counts[Count::LastingFreed as usize], counts[Count::DeadReturned as usize]] = kept_and_left_out();
    counts
}

fn clock() -> Duration {
    static FIRST: OnceLock<Instant> = OnceLock::new();
    FIRST.get_or_init(Instant::now).elapsed()
}

struct Told {
    tick: Option<Duration>,
    since: Option<Duration>,
    in_order: bool,
    before: [u64; COUNTS],
}

impl Told {
    const fn new() -> Told {
        Told { tick: None, since: None, in_order: true, before: [0; COUNTS] }
    }

    fn a_tick(&mut self, now: Duration, in_order: bool, takes_turns: bool) -> Option<String> {
        if let Some(gap) = self.tick.replace(now).map(|last| now.saturating_sub(last)) {
            if gap < SHORT_GAP {
                count(Count::ShortGaps, 1);
            } else if gap > LONG_GAP {
                count(Count::LongGaps, 1);
            }
        }
        let since = *self.since.get_or_insert(now);
        let was = std::mem::replace(&mut self.in_order, in_order);
        let passed = now.saturating_sub(since);
        if !takes_turns || (was == in_order && passed < TOLD_EVERY) {
            return None;
        }
        let counts = counted();
        let line = Self::line(was, passed, std::array::from_fn(|what| counts[what] - self.before[what]));
        (self.since, self.before) = (Some(now), counts);
        Some(line)
    }

    fn line(in_order: bool, passed: Duration, counts: [u64; COUNTS]) -> String {
        let of = |what: Count| counts[what as usize];
        format!(
            "sound order: switch={} seconds={:.1} ticks={} passed={} meeting={} same_bus={} wrong={} advanced={} waits={} \
             wait_ms={:.1} unplayed={} begun={} begun_early={} lasting_freed={} dead_returned={} gaps_under_2ms={} \
             gaps_over_10ms={}",
            u8::from(in_order),
            passed.as_secs_f64(),
            of(Count::Ticks),
            of(Count::Passed),
            of(Count::Meeting),
            of(Count::SameBus),
            of(Count::Wrong),
            of(Count::Advanced),
            of(Count::Waits),
            of(Count::WaitedMicros) as f64 / 1000.0,
            of(Count::Unplayed),
            of(Count::Begun),
            of(Count::BegunEarly),
            of(Count::LastingFreed),
            of(Count::DeadReturned),
            of(Count::ShortGaps),
            of(Count::LongGaps),
        )
    }
}

fn title() -> Title {
    Title::at(BASE.load(Ordering::Acquire))
}

extern "system" fn sends(index: u32, date: u32) {
    if index == NO_QUEUE {
        return;
    }
    SENDS.note(&title(), index as usize, clock());
    let send: extern "system" fn(u32, u32) = unsafe { std::mem::transmute(SEND_BODY.load(Ordering::Acquire)) };
    send(index, date);
}

fn crossed(crossing: &Crossing, in_order: bool) {
    count(Count::Passed, 1);
    count(Count::Meeting, u64::from(crossing.batch.meets_the_graph));
    let Some(bus) = crossing.bus else { return };
    if count(Count::SameBus, 1) <= CROSSINGS_TOLD {
        tracing::info!(
            "sound: a change to the effects of bus {bus} came before an earlier one was carried out; {} ({SWITCH})",
            if in_order { "both are carried out in the order they were written" } else { "the later one is carried out first" }
        );
    }
}

extern "system" fn reads(mixer: usize) {
    let title = title();
    let in_order = IN_ORDER.on();
    let line = {
        let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
        told.a_tick(clock(), in_order, IN_ORDER.takes_turns())
    };
    if let Some(line) = line {
        tracing::info!("{line}");
    }
    count(Count::Ticks, 1);
    let mut crossings = Crossing::all(&title, &SENDS, mixer);
    crossings.iter().for_each(|crossing| crossed(crossing, in_order));
    if in_order {
        count(Count::Advanced, SENDS.put_in_order(&title, mixer));
        crossings = Crossing::all(&title, &SENDS, mixer);
    }
    count(Count::Wrong, crossings.iter().filter(|crossing| crossing.batch.meets_the_graph).count() as u64);
    let read: extern "system" fn(usize) = unsafe { std::mem::transmute(READ_BODY.load(Ordering::Acquire)) };
    read(mixer);
    WAITS.the_mixer_passed();
}

extern "system" fn waits() {
    let title = title();
    let batch = IN_ORDER.on().then(|| title.batch_waited_for(Title::this_thread_s_queue())).flatten();
    let Some((header, of_the_main_thread)) = batch else {
        let wait: extern "system" fn() = unsafe { std::mem::transmute(WAIT_BODY.load(Ordering::Acquire)) };
        return wait();
    };
    let longest = of_the_main_thread.then_some(LONGEST_WAIT_OF_THE_MAIN_THREAD);
    let Some(waited) = WAITS.until_played(header, longest) else { return };
    count(Count::Waits, 1);
    count(Count::WaitedMicros, waited.took.as_micros() as u64);
    if !waited.played {
        let unplayed = &COUNTED[Count::Unplayed as usize];
        told(unplayed, "a thread of the title went on before the mixer had carried out its last orders but one");
    }
}

extern "system" fn writes(bus: u32, order: usize) -> usize {
    if places::changes_the_places(order) {
        EFFECT_PLACES.order_written(&title(), Title::this_thread_s_queue(), bus, order);
    }
    let write: extern "system" fn(u32, usize) -> usize = unsafe { std::mem::transmute(WRITE_BODY.load(Ordering::Acquire)) };
    write(bus, order)
}

extern "system" fn sets_aside(preset: usize, bus: usize) {
    let set_aside: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(SET_ASIDE_BODY.load(Ordering::Acquire)) };
    if read::<u8>(preset + IS_SET_ASIDE) != 0 {
        return set_aside(preset, bus);
    }
    count(Count::Begun, 1);
    let number = read(bus + BUS_NUMBER);
    let Some(effects) = EFFECT_PLACES.once_all_is_played(&title(), number) else { return set_aside(preset, bus) };
    count(Count::BegunEarly, 1);
    if IN_ORDER.on() {
        set_aside(preset, bus_that_holds(&effects, number).as_ptr() as usize);
    } else {
        set_aside(preset, bus);
    }
}

type Hook = (usize, &'static [u8], &'static [usize], usize, &'static AtomicUsize);

fn hooks() -> [Hook; 5] {
    [
        (SEND, &SEND_BYTES[..12], &[8], sends as *const () as usize, &SEND_BODY),
        (WAIT, &WAIT_BYTES[..9], &[5], waits as *const () as usize, &WAIT_BODY),
        (WRITE, &WRITE_BYTES[..5], &[], writes as *const () as usize, &WRITE_BODY),
        (SET_ASIDE, &SET_ASIDE_BYTES[..6], &[], sets_aside as *const () as usize, &SET_ASIDE_BODY),
        (READ, &READ_BYTES[..7], &[], reads as *const () as usize, &READ_BODY),
    ]
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN) }?;
    BASE.store(base, Ordering::Release);
    for (rva, entry, relative, hook, body) in hooks() {
        unsafe { coroq_loader::detour(base + rva, entry, relative, hook, body) }.map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "above 45 images a second the title can end an effect of its sound before it begins it";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("sound: not placed for this build; {WITHOUT}");
    } else if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("sound: {WITHOUT} ({SWITCH}=0)");
    } else if let Err(e) = unsafe { place(base) } {
        tracing::warn!("sound: not placed ({SWITCH}): {e}; {WITHOUT}");
    } else {
        tracing::info!(
            "sound: changes of one effect are carried out in the order the title's threads wrote them, at title+{READ:#x} \
             ({SWITCH}=0: as the title does)"
        );
    }
}
