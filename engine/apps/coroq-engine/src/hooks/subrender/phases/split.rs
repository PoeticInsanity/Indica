// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) mod left;
pub(super) mod order;
mod parts;
mod proof;
mod sites;
mod sync;
pub(super) mod waits;

use std::cell::{Cell, UnsafeCell};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use coroq_hle::diag::turns::Turns;

use super::schedule::{self, CallSite, MOST_SLOTS, Queued};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Wait {
    None,
    Past46,
    Past47,
    Full,
}

impl Wait {
    fn read(value: Option<&str>) -> Self {
        match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("none" | "0" | "off") => Self::None,
            Some("past47" | "47") => Self::Past47,
            Some("full" | "all") => Self::Full,
            _ => Self::Past46,
        }
    }
}

pub(super) struct Switches {
    lighting: bool,
    three_way: bool,
    four_way: bool,
    p11: bool,
    pub(super) sync: Wait,
    a2_first: bool,
    c_after_a1: bool,
    a1_after_writes: bool,
    blocks_in_order: bool,
    part_constants: bool,
    left_bound: bool,
    fallback: bool,
    proof: proof::Proof,
    pub(super) profile: bool,
}

fn opted_in(value: Option<&str>) -> bool {
    value.is_some_and(|v| ["1", "true", "on", "yes"].iter().any(|s| v.trim().eq_ignore_ascii_case(s)))
}

fn kept_on(value: Option<&str>) -> bool {
    !value.is_some_and(|v| ["0", "off", "false", "no"].iter().any(|s| v.trim().eq_ignore_ascii_case(s)))
}

pub(super) fn switches() -> &'static Switches {
    static SWITCHES: OnceLock<Switches> = OnceLock::new();
    SWITCHES.get_or_init(|| {
        let var = |name: &str| std::env::var(name).ok();
        let proof = proof::asked(var("COROQ_SPLIT_PROOF").as_deref());
        let asked = |name: &str| var(name).map_or(proof != proof::Proof::Off, |v| opted_in(Some(&v)));
        let lighting = asked("COROQ_LIGHTING_SPLIT");
        let sync = Wait::read(var("COROQ_LIGHTING_3WAY_SYNC").as_deref());
        let three_way = lighting && sync != Wait::None && kept_on(var("COROQ_LIGHTING_SPLIT_3WAY").as_deref());
        let four_way = three_way && kept_on(var("COROQ_LIGHTING_SPLIT_4WAY").as_deref());
        Switches {
            lighting,
            three_way,
            four_way,
            p11: asked("COROQ_P11_SPLIT"),
            sync,
            a2_first: kept_on(var("COROQ_SUBRENDER_A2_FIRST").as_deref()),
            c_after_a1: kept_on(var("COROQ_LIGHTING_4WAY_C_AFTER_A1").as_deref()),
            a1_after_writes: kept_on(var("COROQ_LIGHTING_A1_AFTER_WRITES").as_deref()),
            blocks_in_order: kept_on(var("COROQ_LIGHTING_BLOCKS_IN_ORDER").as_deref()),
            part_constants: kept_on(var("COROQ_LIGHTING_PART_CONSTANTS").as_deref()),
            left_bound: kept_on(var("COROQ_SPLIT_LEFT_BOUND").as_deref()),
            fallback: kept_on(var("COROQ_SPLIT_FALLBACK").as_deref()),
            proof,
            profile: opted_in(var("COROQ_LIGHTING_PROF").as_deref()),
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Part {
    LightA,
    LightA2,
    LightB,
    LightC,
    P11A,
    P11B,
}

const ROLE_A: u8 = 1;
const ROLE_B: u8 = 2;
const ROLE_C: u8 = 3;
const ROLE_A2: u8 = 4;

const LIGHT_A_BIT: u32 = 1 << 0;
const LIGHT_A2_BIT: u32 = 1 << 1;
const LIGHT_B_BIT: u32 = 1 << 2;
const LIGHT_C_BIT: u32 = 1 << 3;
const P11_A_BIT: u32 = 1 << 0;
const P11_B_BIT: u32 = 1 << 1;

const KEY_BASE: usize = 0x7FFF_FF00;

impl Part {
    pub(super) fn duration_rva(self) -> usize {
        KEY_BASE
            + match self {
                Self::LightA => 0,
                Self::LightA2 => 1,
                Self::LightB => 2,
                Self::LightC => 3,
                Self::P11A => 4,
                Self::P11B => 5,
            }
    }

    pub(super) fn number(self) -> u8 {
        self as u8 + 1
    }

    pub(super) fn lights(self) -> bool {
        !matches!(self, Self::P11A | Self::P11B)
    }

    pub(super) fn ready(self) -> bool {
        self != Self::P11B || (sync::p11_ready() && sync::P11_EARLIER.all_began())
    }

    pub(super) fn seed(self) -> Option<u32> {
        let frame = FRAME.load(Ordering::Acquire);
        match self {
            Self::LightA if frame & FRAME_FOUR != 0 => Some(5_000),
            Self::LightA if frame & FRAME_THREE != 0 => Some(11_000),
            Self::LightA => None,
            Self::LightA2 => Some(6_000),
            Self::LightB => Some(if frame & FRAME_THREE != 0 { 7_500 } else { 22_500 }),
            Self::LightC => Some(5_500),
            Self::P11A if frame & FRAME_P11 != 0 => Some(4_800),
            Self::P11A => None,
            Self::P11B => Some(5_200),
        }
    }

    fn light_role(self) -> u8 {
        match self {
            Self::LightA => ROLE_A,
            Self::LightB => ROLE_B,
            Self::LightC => ROLE_C,
            Self::LightA2 => ROLE_A2,
            Self::P11A | Self::P11B => 0,
        }
    }
}

#[repr(C, align(64))]
struct Record([usize; 8]);

#[repr(transparent)]
struct StaticPhase(UnsafeCell<Record>);

unsafe impl Sync for StaticPhase {}

impl StaticPhase {
    const fn new(id: u32) -> Self {
        Self(UnsafeCell::new(Record([0, 0, 0, (id as usize) << 32, 0, 0, 0, 0])))
    }

    fn at(&self) -> usize {
        self.0.get() as usize
    }

    unsafe fn write(&self, function: usize, this: usize, argument: u32, id: u32) {
        let words = unsafe { &mut (*self.0.get()).0 };
        words[0] = 0;
        words[1] = function;
        words[2] = this;
        words[3] = argument as usize | (id as usize) << 32;
    }
}

static PART_A2: StaticPhase = StaticPhase::new(1);
static PART_B: StaticPhase = StaticPhase::new(1);
static PART_C: StaticPhase = StaticPhase::new(1);
static P11_B: StaticPhase = StaticPhase::new(0x0B);

struct ListClear {
    parts: AtomicU32,
    count: AtomicUsize,
}

impl ListClear {
    const fn new() -> Self {
        Self { parts: AtomicU32::new(0), count: AtomicUsize::new(0) }
    }

    fn shared_by(&self, parts: u32) {
        self.count.store(0, Ordering::Relaxed);
        self.parts.store(parts, Ordering::Release);
    }

    fn put_off(&self, count: usize) {
        self.count.store(count, Ordering::Release);
    }

    unsafe fn part_ended(&self) {
        if self.parts.fetch_sub(1, Ordering::AcqRel) != 1 {
            return;
        }
        let count = self.count.swap(0, Ordering::AcqRel);
        if count != 0 {
            unsafe { (count as *mut u32).write(0) };
        }
    }
}

static LIGHT_SOURCE: AtomicUsize = AtomicUsize::new(0);
static P11_SOURCE: AtomicUsize = AtomicUsize::new(0);
static LIGHT_TIER: AtomicU8 = AtomicU8::new(0);
static LIGHT_IN_FLIGHT: AtomicU32 = AtomicU32::new(0);
static P11_IN_FLIGHT: AtomicU32 = AtomicU32::new(0);
static LIGHT_UNDRAINED: AtomicU64 = AtomicU64::new(0);
static P11_UNDRAINED: AtomicU64 = AtomicU64::new(0);
static P11_LIST: ListClear = ListClear::new();

const COUNTS_THE_STARS: u32 = 0x24;

const FRAME_LIGHT: u8 = 1;
const FRAME_THREE: u8 = 2;
const FRAME_FOUR: u8 = 4;
const FRAME_P11: u8 = 8;
static FRAME: AtomicU8 = AtomicU8::new(0);

static LIGHT_PLACED: AtomicBool = AtomicBool::new(false);
static THREE_PLACED: AtomicBool = AtomicBool::new(false);
static FOUR_PLACED: AtomicBool = AtomicBool::new(false);
static P11_PLACED: AtomicBool = AtomicBool::new(false);
static PLACED: AtomicBool = AtomicBool::new(false);

static BASE: AtomicUsize = AtomicUsize::new(0);
static TLS_INDEX: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static LIGHT_ROLE: Cell<u8> = const { Cell::new(0) };
    static LIGHT_PART_TIER: Cell<u8> = const { Cell::new(0) };
    static P11_ROLE: Cell<u8> = const { Cell::new(0) };
}

fn base() -> usize {
    BASE.load(Ordering::Relaxed)
}

unsafe fn thread_block() -> usize {
    let index = TLS_INDEX.load(Ordering::Relaxed);
    let slots: *const usize;
    unsafe {
        std::arch::asm!("mov {}, gs:[0x58]", out(reg) slots, options(nostack, readonly, preserves_flags));
        *slots.add(index)
    }
}

pub(super) fn placed() -> bool {
    PLACED.load(Ordering::Acquire)
}

fn claim(in_flight: &AtomicU32, mask: u32) -> bool {
    in_flight.compare_exchange(0, mask, Ordering::AcqRel, Ordering::Acquire).is_ok()
}

fn release(in_flight: &AtomicU32, bit: u32) -> bool {
    in_flight.fetch_and(!bit, Ordering::Release) & !bit == 0
}

fn is_source(source: &AtomicUsize, phase: usize) -> bool {
    phase != 0 && source.load(Ordering::Acquire) == phase
}

fn take_source(source: &AtomicUsize, phase: usize) -> bool {
    is_source(source, phase) && source.compare_exchange(phase, 0, Ordering::AcqRel, Ordering::Acquire).is_ok()
}

fn undrained(what: &str, skips: &AtomicU64, in_flight: &AtomicU32) {
    let n = skips.fetch_add(1, Ordering::Relaxed) + 1;
    if n == 1 || (n >= 64 && n.is_power_of_two()) {
        tracing::warn!(
            "render phases: the {what} split of the frame before still runs (parts {:#x}); this frame is not split ({n} so far)",
            in_flight.load(Ordering::Acquire)
        );
    }
}

pub(super) fn part_of(phase: usize) -> Option<Part> {
    if phase == 0 || !placed() {
        return None;
    }
    if phase == PART_A2.at() {
        Some(Part::LightA2)
    } else if phase == PART_B.at() {
        Some(Part::LightB)
    } else if phase == PART_C.at() {
        Some(Part::LightC)
    } else if phase == P11_B.at() {
        Some(Part::P11B)
    } else if is_source(&LIGHT_SOURCE, phase) {
        Some(Part::LightA)
    } else if is_source(&P11_SOURCE, phase) {
        Some(Part::P11A)
    } else {
        None
    }
}

fn claim_part(phase: usize) -> Option<Part> {
    if phase == 0 || !placed() {
        return None;
    }
    if phase == PART_A2.at() {
        Some(Part::LightA2)
    } else if phase == PART_B.at() {
        Some(Part::LightB)
    } else if phase == PART_C.at() {
        Some(Part::LightC)
    } else if phase == P11_B.at() {
        Some(Part::P11B)
    } else if take_source(&LIGHT_SOURCE, phase) {
        Some(Part::LightA)
    } else if take_source(&P11_SOURCE, phase) {
        Some(Part::P11A)
    } else {
        None
    }
}

pub(super) struct Running {
    part: Part,
    tier: u8,
    started: u64,
}

impl Running {
    pub(super) fn part(&self) -> Part {
        self.part
    }

    pub(super) fn raised(&self, every_part: bool) -> bool {
        match self.part {
            Part::LightA2 => true,
            Part::LightA => every_part || self.tier != 4,
            Part::LightB => every_part,
            Part::LightC | Part::P11A | Part::P11B => false,
        }
    }
}

pub(super) fn begin(phase: usize) -> Option<Running> {
    sync::P11_EARLIER.began(phase);
    let Some(part) = claim_part(phase) else {
        proof::phase_begins(phase);
        return None;
    };
    let mut tier = 0;
    match part {
        Part::P11A => {
            sync::p11_signal();
            P11_ROLE.with(|r| r.set(1));
        }
        Part::P11B => {
            sync::p11_wait();
            P11_ROLE.with(|r| r.set(2));
        }
        _ => {
            tier = LIGHT_TIER.load(Ordering::Acquire);
            LIGHT_ROLE.with(|r| r.set(part.light_role()));
            LIGHT_PART_TIER.with(|t| t.set(tier));
            sync::MY_EPOCH.with(|e| e.set(sync::epoch()));
            if part == Part::LightA && tier == 4 {
                sync::a1_started();
            }
            order::began(part.light_role());
        }
    }
    left::began(part, tier);
    proof::part_begins(part, tier);
    sync::BLOCKED_US.with(|b| b.set(0));
    let mut started = 0;
    if switches().profile {
        started = sync::now_us().max(1);
        waits::began(part, started);
    }
    Some(Running { part, tier, started })
}

pub(super) fn end(running: Running) -> u64 {
    proof::leave();
    left::ended();
    let Running { part, tier, started } = running;
    let blocked = sync::BLOCKED_US.with(Cell::get);
    match part {
        Part::P11A | Part::P11B => {
            if part == Part::P11A {
                sync::p11_signal();
            }
            P11_ROLE.with(|r| r.set(0));
            unsafe { P11_LIST.part_ended() };
            release(&P11_IN_FLIGHT, if part == Part::P11A { P11_A_BIT } else { P11_B_BIT });
        }
        _ => {
            if part == Part::LightA && tier == 4 {
                sync::a1_done();
            } else if part == Part::LightA || part == Part::LightA2 {
                sync::a_done();
            } else if part == Part::LightB {
                sync::b_done();
            }
            order::left(part.light_role(), tier);
            LIGHT_ROLE.with(|r| r.set(0));
            LIGHT_PART_TIER.with(|t| t.set(0));
            let bit = match part {
                Part::LightA => LIGHT_A_BIT,
                Part::LightA2 => LIGHT_A2_BIT,
                Part::LightB => LIGHT_B_BIT,
                _ => LIGHT_C_BIT,
            };
            let (first, now) = if started == 0 { (0, 0) } else { (waits::first(), sync::now_us()) };
            if release(&LIGHT_IN_FLIGHT, bit) {
                waits::all_ended(first, now);
            }
        }
    }
    if started != 0 {
        waits::ended();
        profile(part, sync::now_us().saturating_sub(started));
    }
    blocked
}

fn profile(part: Part, took: u64) {
    let lighting = !matches!(part, Part::P11A | Part::P11B);
    if (lighting && took < 1000) || (!lighting && took < 500) {
        return;
    }
    let ms = |c: &AtomicU64| c.swap(0, Ordering::Relaxed) as f64 / 120_000.0;
    let total = match part {
        Part::LightA => &sync::PROFILE_A_US,
        Part::LightA2 => &sync::PROFILE_A2_US,
        Part::LightB => &sync::PROFILE_B_US,
        Part::LightC => &sync::PROFILE_C_US,
        Part::P11A => &sync::PROFILE_P11_A_US,
        Part::P11B => &sync::PROFILE_P11_B_US,
    };
    total.fetch_add(took, Ordering::Relaxed);
    if part == Part::LightA && (sync::PROFILE_FRAMES.fetch_add(1, Ordering::Relaxed) + 1) % 120 == 0 {
        tracing::info!(
            "lighting split over 120 frames (COROQ_LIGHTING_PROF): A {:.2} ms (waited {:.2} ms), A2 {:.2} ms \
             (waited {:.2} ms), B {:.2} ms (waited {:.2} ms), C {:.2} ms (waited {:.2} ms); {}",
            ms(&sync::PROFILE_A_US),
            ms(&sync::PROFILE_A_WAIT_US),
            ms(&sync::PROFILE_A2_US),
            ms(&sync::PROFILE_A2_WAIT_US),
            ms(&sync::PROFILE_B_US),
            ms(&sync::PROFILE_B_WAIT_US),
            ms(&sync::PROFILE_C_US),
            ms(&sync::PROFILE_C_WAIT_US),
            waits::span_says(120.0)
        );
        waits::tell(part, 120.0);
    }
    if part == Part::P11A && (sync::PROFILE_P11_FRAMES.fetch_add(1, Ordering::Relaxed) + 1) % 120 == 0 {
        tracing::info!(
            "phase 11 split over 120 frames (COROQ_LIGHTING_PROF): A {:.2} ms, B {:.2} ms (waited {:.2} ms)",
            ms(&sync::PROFILE_P11_A_US),
            ms(&sync::PROFILE_P11_B_US),
            ms(&sync::PROFILE_P11_B_WAIT_US)
        );
        waits::tell(part, 120.0);
    }
}

struct PhaseRing {
    entries: *mut usize,
    write: *mut u32,
    read: usize,
    count: *mut u32,
}

impl PhaseRing {
    unsafe fn of(list: usize) -> Self {
        Self {
            entries: (list + 0x50) as *mut usize,
            write: (list + 0x450) as *mut u32,
            read: unsafe { ((list + 0x454) as *const u32).read() } as usize,
            count: (list + 0x458) as *mut u32,
        }
    }

    unsafe fn at(&self, k: usize) -> usize {
        unsafe { self.entries.add((self.read + 1 + k) % 128).read() }
    }

    unsafe fn insert_after(&self, k: usize, count: usize, added: &[usize]) {
        let n = added.len();
        unsafe {
            for j in (k + 1..count).rev() {
                let from = (self.read + 1 + j) % 128;
                let to = (self.read + 1 + j + n) % 128;
                self.entries.add(to).write(self.entries.add(from).read());
            }
            for (i, &phase) in added.iter().enumerate() {
                self.entries.add((self.read + 1 + k + 1 + i) % 128).write(phase);
            }
            let write = self.write.read() as usize;
            self.write.write(((write + n) % 128) as u32);
            self.count.write((count + n) as u32);
        }
    }

    unsafe fn on_the_main_thread(list: usize, id: u32) -> bool {
        unsafe {
            let flags = ((list + 0x530) as *const usize).read();
            flags == 0 || ((flags + id as usize * 4) as *const u32).read() == 0x8000_0000
        }
    }

    unsafe fn threaded_before(&self, list: usize, k: usize, id: u32) -> impl Iterator<Item = usize> {
        let threaded = unsafe { !Self::on_the_main_thread(list, id) };
        (0..if threaded { k } else { 0 })
            .map(|j| unsafe { self.at(j) })
            .filter(move |&phase| phase != 0 && unsafe { phase_fields(phase) }.4 == id)
    }

    unsafe fn usable(&self, list: usize, room: usize, id: u32) -> Option<usize> {
        unsafe {
            let write = self.write.read() as usize;
            let count = self.count.read() as usize;
            if count < 4 || count + room > 121 || (self.read + count) % 128 != write % 128 {
                return None;
            }
            (!Self::on_the_main_thread(list, id)).then_some(count)
        }
    }
}

unsafe fn phase_fields(phase: usize) -> (usize, usize, usize, u32, u32) {
    unsafe {
        (
            (phase as *const usize).read(),
            ((phase + 0x08) as *const usize).read(),
            ((phase + 0x10) as *const usize).read(),
            ((phase + 0x18) as *const u32).read(),
            ((phase + 0x1C) as *const u32).read(),
        )
    }
}

fn inject_lighting(list: usize, base: usize) -> u8 {
    let s = switches();
    let three = THREE_PLACED.load(Ordering::Acquire) && s.three_way;
    let four = three && FOUR_PLACED.load(Ordering::Acquire) && s.four_way;
    let a2_flag = if four { unsafe { parts::a2_flag((base + sites::LIGHTING_FLAG_CELL) as *const usize) } } else { None };
    let four = a2_flag.is_some();
    let added = if four { 3 } else if three { 2 } else { 1 };
    unsafe {
        let ring = PhaseRing::of(list);
        let Some(count) = ring.usable(list, added, 1) else {
            return 0;
        };
        let ours = [PART_A2.at(), PART_B.at(), PART_C.at()];
        let target = base + sites::LIGHTING_PHASE;
        let found = (0..count).find(|&j| {
            let phase = ring.at(j);
            if phase == 0 || ours.contains(&phase) {
                return false;
            }
            let (wait, function, _, _, id) = phase_fields(phase);
            wait == 0 && function == target && id == 1
        });
        let Some(k) = found else {
            return 0;
        };
        let mask = LIGHT_A_BIT
            | LIGHT_B_BIT
            | if three { LIGHT_C_BIT } else { 0 }
            | if four { LIGHT_A2_BIT } else { 0 };
        if !claim(&LIGHT_IN_FLIGHT, mask) {
            undrained("lighting", &LIGHT_UNDRAINED, &LIGHT_IN_FLIGHT);
            return 0;
        }
        let source = ring.at(k);
        let (_, _, this, argument, _) = phase_fields(source);
        LIGHT_TIER.store(if four { 4 } else if three { 3 } else { 2 }, Ordering::Relaxed);
        order::start(sync::light_reset(four && s.c_after_a1));
        waits::queued();
        left::start(left::LIGHTING);
        LIGHT_SOURCE.store(source, Ordering::Release);
        if let Some(flag) = a2_flag {
            parts::A2_FLAG.store(flag, Ordering::Release);
            PART_A2.write(parts::lighting_a2 as *const () as usize, this, argument, 1);
        }
        PART_B.write(parts::lighting_b as *const () as usize, this, argument, 1);
        if three {
            PART_C.write(parts::lighting_c as *const () as usize, this, argument, 1);
        }
        let all = [PART_A2.at(), PART_B.at(), PART_C.at()];
        let inserted: &[usize] = if four {
            &all
        } else if three {
            &all[1..]
        } else {
            &all[1..2]
        };
        ring.insert_after(k, count, inserted);
        FRAME_LIGHT | if three { FRAME_THREE } else { 0 } | if four { FRAME_FOUR } else { 0 }
    }
}

fn inject_p11(list: usize, base: usize) -> u8 {
    unsafe {
        let ring = PhaseRing::of(list);
        let Some(count) = ring.usable(list, 1, 0x0B) else {
            return 0;
        };
        let target = base + sites::P11_PHASE;
        let found = (0..count).find(|&j| {
            let phase = ring.at(j);
            if phase == 0 || phase == P11_B.at() {
                return false;
            }
            let (_, function, _, _, id) = phase_fields(phase);
            function == target && id == 0x0B
        });
        let Some(k) = found else {
            return 0;
        };
        if !claim(&P11_IN_FLIGHT, P11_A_BIT | P11_B_BIT) {
            undrained("phase 11", &P11_UNDRAINED, &P11_IN_FLIGHT);
            return 0;
        }
        let source = ring.at(k);
        let (wait, _, this, argument, _) = phase_fields(source);
        let ready = wait == 0 || AtomicI32::from_ptr(wait as *mut i32).load(Ordering::Acquire) < 0;
        if !sync::P11_EARLIER.set(ring.threaded_before(list, k, COUNTS_THE_STARS)) {
            P11_IN_FLIGHT.store(0, Ordering::Release);
            return 0;
        }
        sync::p11_reset(ready);
        left::start(left::P11);
        P11_LIST.shared_by(2);
        P11_SOURCE.store(source, Ordering::Release);
        P11_B.write(parts::p11_b as *const () as usize, this, argument, 0x0B);
        ring.insert_after(k, count, &[P11_B.at()]);
        FRAME_P11
    }
}

pub(super) fn before_phases(list: usize) {
    static TURNS: Turns = Turns::of("COROQ_LIGHTING_SPLIT");
    let base = base();
    if !placed() || base == 0 || list == 0 {
        return;
    }
    let mut frame = 0;
    let parts = proof::frame() && !left::second_context(base);
    if LIGHT_PLACED.load(Ordering::Acquire) && TURNS.on() && !order::LIGHTING_WHOLE.holds() && parts {
        frame |= inject_lighting(list, base);
    }
    if P11_PLACED.load(Ordering::Acquire) {
        parts::release_sky_value();
        if !order::P11_WHOLE.holds() && parts {
            frame |= inject_p11(list, base);
        }
    }
    FRAME.store(frame, Ordering::Release);
}

pub(super) fn after_phases() {
    FRAME.store(0, Ordering::Release);
}

pub(super) fn phase_ended(phase: usize) {
    proof::leave();
    sync::P11_EARLIER.ended(phase);
}

pub(super) struct LightingOrder {
    producer: usize,
    a1: Option<usize>,
    before_b: bool,
    before_c: bool,
}

impl LightingOrder {
    pub(super) fn current() -> Option<Self> {
        if !placed() {
            return None;
        }
        let frame = FRAME.load(Ordering::Acquire);
        let s = switches();
        Self::while_queued(
            frame & FRAME_THREE != 0,
            frame & FRAME_FOUR != 0,
            LIGHT_IN_FLIGHT.load(Ordering::Acquire) & LIGHT_A2_BIT != 0,
            LIGHT_SOURCE.load(Ordering::Acquire),
            s.a2_first,
            s.c_after_a1,
            s.sync,
        )
    }

    fn while_queued(
        three: bool,
        four: bool,
        a2_in_flight: bool,
        source: usize,
        a2_first: bool,
        c_after_a1: bool,
        sync: Wait,
    ) -> Option<Self> {
        let a1 = (four && c_after_a1 && source != 0).then_some(source);
        if !three || (four && !a2_in_flight && a1.is_none()) {
            return None;
        }
        let producer = if four { PART_A2.at() } else { source };
        let before_b = four && a2_first;
        let before_c = sync != Wait::None;
        (producer != 0 && (before_b || before_c)).then_some(Self { producer, a1, before_b, before_c })
    }

    pub(super) fn is_producer(&self, phase: usize) -> bool {
        phase == self.producer
    }

    pub(super) fn is_a1(&self, phase: usize) -> bool {
        self.a1 == Some(phase)
    }

    fn is_consumer(&self, phase: usize) -> bool {
        (self.before_b && phase == PART_B.at()) || (self.before_c && phase == PART_C.at())
    }

    pub(super) fn plan(&self, seen: &mut [Queued], phases: &[usize], ahead: usize, order: &mut [u8; MOST_SLOTS]) -> usize {
        if let Some(j) = phases.iter().position(|&phase| self.is_a1(phase))
            && seen[j].ahead_weight() != 0
        {
            seen[j].weight = u32::MAX;
        }
        let n = seen.len();
        let went = schedule::order_wave(seen, ahead, order);
        self.arrange(&mut order[..n], |i| (seen[i].ahead_weight() != 0).then_some(phases[i]));
        order[went..n].sort_unstable();
        went
    }

    fn arrange(&self, order: &mut [u8], ready: impl Fn(usize) -> Option<usize>) {
        let (mut producer, mut b, mut c) = (None, None, None);
        for (at, &i) in order.iter().enumerate() {
            match ready(usize::from(i)) {
                Some(phase) if phase == self.producer => producer = Some(at),
                Some(phase) if self.before_b && phase == PART_B.at() => b = Some(at),
                Some(phase) if self.before_c && phase == PART_C.at() => c = Some(at),
                _ => {}
            }
        }
        let Some(mut producer) = producer else {
            return;
        };
        for consumer in [b, c].into_iter().flatten() {
            if consumer < producer {
                order.swap(consumer, producer);
                producer = consumer;
            }
        }
    }

    pub(super) fn pick(
        &self,
        ready_head: Option<usize>,
        best_phase: usize,
        pick: usize,
        producer: Option<usize>,
        a1: Option<usize>,
    ) -> usize {
        let pick = self.producer_pick(ready_head, best_phase, pick, producer);
        let c = PART_C.at();
        let picks_c = if pick == 0 { ready_head == Some(c) } else { best_phase == c && Some(pick) != producer };
        let a1 = if ready_head.is_some_and(|phase| self.is_a1(phase)) { Some(0) } else { a1 };
        match a1 {
            Some(at) if picks_c => at,
            _ => pick,
        }
    }

    fn producer_pick(&self, ready_head: Option<usize>, best_phase: usize, pick: usize, producer: Option<usize>) -> usize {
        if let Some(k) = producer
            && ready_head.is_some_and(|phase| self.is_consumer(phase))
        {
            return k;
        }
        if pick != 0 && self.is_consumer(best_phase) {
            if ready_head == Some(self.producer) {
                return 0;
            }
            return producer.unwrap_or(pick);
        }
        pick
    }
}

pub(super) const RETAIL: (&str, usize) = (sites::RETAIL, sites::RETAIL_RUN_PHASES);

pub(super) fn retail(build: &str, run_phases: usize) -> bool {
    build.eq_ignore_ascii_case(RETAIL.0) && run_phases == RETAIL.1
}

pub(super) fn wanted(build: &str, run_phases: usize) -> bool {
    let s = switches();
    (s.lighting || s.p11) && retail(build, run_phases)
}

#[derive(Clone, Copy)]
enum Hook {
    Call(usize),
    Jump(usize),
}

unsafe fn place_sites(base: usize, sites: &[(CallSite, Hook)]) -> Result<(), String> {
    let read = |site: &CallSite| unsafe { ((base + site.rva) as *const [u8; 5]).read_unaligned() };
    let place = |site: &CallSite, hook: Hook| unsafe {
        match hook {
            Hook::Call(f) => coroq_loader::call_site(base + site.rva, &site.bytes, f),
            Hook::Jump(f) => coroq_loader::replace(base + site.rva, &site.bytes, f),
        }
    };
    let undo = |site: &CallSite| unsafe {
        let now = ((base + site.rva) as *const [u8; 5]).read_unaligned();
        coroq_loader::patch(base + site.rva, &now, &site.bytes)
    };
    schedule::place_group(sites, read, place, undo)
}

pub(super) fn install(base: usize, build: &str, run_phases: usize, run_task_placed: bool, phases_detoured: bool) {
    let s = switches();
    tracing::info!(
        "render phases: lighting split {} (COROQ_LIGHTING_SPLIT, off by default, =1 turns it on; COROQ_LIGHTING_SPLIT_3WAY {}, \
         COROQ_LIGHTING_SPLIT_4WAY {}, COROQ_LIGHTING_3WAY_SYNC {:?}), phase 11 split {} (COROQ_P11_SPLIT, off by default, \
         =1 turns it on)",
        s.lighting,
        s.three_way,
        s.four_way,
        s.sync,
        s.p11
    );
    if !wanted(build, run_phases) {
        if s.lighting || s.p11 {
            tracing::info!("render phases: no split, this build is not the one its call sites were checked on");
        }
        return;
    }
    let Some(tls) = coroq_loader::title_tls_index() else {
        tracing::warn!("render phases: no split, the title's thread block index is not known");
        return;
    };
    if !run_task_placed || !phases_detoured {
        tracing::warn!("render phases: no split, the task runner or the phases' start is not redirected");
        return;
    }
    BASE.store(base, Ordering::Release);
    TLS_INDEX.store(tls as usize, Ordering::Release);
    parts::aim(base);
    let free = unsafe {
        sites::verify(base, &sites::FREE_PHASE_CHECKS).and_then(|()| {
            coroq_loader::detour(
                base + sites::FREE_PHASE,
                &sites::FREE_PHASE_ENTRY,
                &[],
                parts::release_phase as *const () as usize,
                &parts::RELEASE_PHASE,
            )
            .map_err(|e| e.to_string())
        })
    };
    if let Err(why) = free {
        tracing::warn!("render phases: no split, the phase release not redirected: {why}");
        return;
    }
    PLACED.store(true, Ordering::Release);
    unsafe { left::place(base) };
    if s.lighting {
        install_lighting(base, s);
    }
    if s.p11 {
        let placed = unsafe {
            sites::verify(base, &sites::P11_CHECKS).and_then(|()| {
                place_sites(
                    base,
                    &[
                        (sites::P11_58, Hook::Jump(parts::coroq_p11_at_58 as *const () as usize)),
                        (sites::P11_6D, Hook::Jump(parts::coroq_p11_at_6d as *const () as usize)),
                        (sites::P11_ENTER, Hook::Call(parts::p11_enter as *const () as usize)),
                        (sites::P11_LIST_CLEAR, Hook::Jump(parts::coroq_p11_list_clear as *const () as usize)),
                        (sites::P11_SKY, Hook::Call(parts::p11_sky as *const () as usize)),
                        (sites::SKY_VALUE_READ, Hook::Call(parts::sky_value_read as *const () as usize)),
                    ],
                )
            })
        };
        match placed {
            Ok(()) => {
                P11_PLACED.store(true, Ordering::Release);
                tracing::info!(
                    "render phases: phase 11 split placed (A to marker 0x6c, B from 0x6d; the phase's wait once, in A; \
                     the frame's list cleared when both have ended)"
                );
            }
            Err(why) => tracing::warn!("render phases: phase 11 left whole: {why}"),
        }
    }
    proof::start(s.proof, LIGHT_PLACED.load(Ordering::Acquire) || P11_PLACED.load(Ordering::Acquire));
}

fn install_lighting(base: usize, s: &Switches) {
    let two = unsafe {
        sites::verify(base, &sites::LIGHT_2WAY_CHECKS)
            .and_then(|()| sites::verify(base, &sites::LIGHT_STATE_CHECKS))
            .and_then(|()| sites::verify_tls_load(base, &sites::LIGHT_49_PREFIX))
            .and_then(|()| {
                place_sites(
                    base,
                    &[
                        (sites::LIGHT_VP, Hook::Call(parts::coroq_light_vp as *const () as usize)),
                        (sites::LIGHT_3F, Hook::Jump(parts::coroq_light_at_3f as *const () as usize)),
                        (sites::MIRROR_WEIGHTS, Hook::Call(parts::mirror_weights as *const () as usize)),
                        (sites::LIGHT_47, Hook::Call(parts::light_at_47 as *const () as usize)),
                        (sites::LIGHT_49, Hook::Jump(parts::coroq_light_at_49 as *const () as usize)),
                        (sites::LIGHT_49B, Hook::Call(parts::light_at_49b as *const () as usize)),
                        (sites::LIGHT_62EB, Hook::Call(parts::light_at_62eb as *const () as usize)),
                        (sites::LIGHT_4E, Hook::Call(parts::light_at_4e as *const () as usize)),
                    ],
                )
            })
    };
    if let Err(why) = two {
        tracing::warn!("render phases: lighting left whole: {why}");
        return;
    }
    LIGHT_PLACED.store(true, Ordering::Release);
    let mut three = false;
    let mut four = false;
    if s.three_way {
        let placed = unsafe {
            sites::verify(base, &sites::LIGHT_3WAY_CHECKS).and_then(|()| {
                place_sites(
                    base,
                    &[
                        (sites::LIGHT_48, Hook::Call(parts::light_at_48 as *const () as usize)),
                        (sites::LIGHT_63B4, Hook::Jump(parts::coroq_light_at_63b4 as *const () as usize)),
                    ],
                )
            })
        };
        match placed {
            Ok(()) => {
                THREE_PLACED.store(true, Ordering::Release);
                three = true;
            }
            Err(why) => tracing::warn!("render phases: lighting split in two ways only: {why}"),
        }
    }
    if three && s.four_way {
        let placed = unsafe {
            sites::verify(base, &sites::LIGHT_4WAY_CHECKS).and_then(|()| {
                place_sites(base, &[(sites::LIGHT_5120, Hook::Jump(parts::coroq_light_at_5120 as *const () as usize))])
            })
        };
        match placed {
            Ok(()) => {
                FOUR_PLACED.store(true, Ordering::Release);
                four = true;
            }
            Err(why) => tracing::warn!("render phases: lighting split in three ways only: {why}"),
        }
    }
    tracing::info!(
        "render phases: lighting split placed in {} ways (part C waits {:?}, and in four ways until A1 has left \
         the title, A1 taking its wave's first credit and no thread starting C ahead of it: {}, \
         COROQ_LIGHTING_4WAY_C_AFTER_A1; A2 ahead of B: {}, COROQ_SUBRENDER_A2_FIRST; each part's viewport its own, \
         mirror weights shared with B and C after the handoff, the reflections lit in B after it)",
        if four { 4 } else if three { 3 } else { 2 },
        s.sync,
        s.c_after_a1,
        s.a2_first
    );
    tracing::info!("render phases: lighting split: {}", order::says(s));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned(order: Option<&LightingOrder>, wave: &[(usize, u32, bool)], ahead: usize) -> (usize, Vec<usize>) {
        let mut seen: Vec<Queued> = wave.iter().map(|&(_, weight, ready)| Queued::new(ready, weight)).collect();
        let phases: Vec<usize> = wave.iter().map(|&(phase, _, _)| phase).collect();
        let mut out = [0u8; MOST_SLOTS];
        let went = match order {
            Some(order) => order.plan(&mut seen, &phases, ahead, &mut out),
            None => schedule::order_wave(&seen, ahead, &mut out),
        };
        (went, out[..wave.len()].iter().map(|&i| usize::from(i) + 1).collect())
    }

    fn four_way(source: usize, a2_first: bool, c_after_a1: bool) -> LightingOrder {
        LightingOrder::while_queued(true, true, true, source, a2_first, c_after_a1, Wait::Past46).unwrap()
    }

    #[test]
    fn a_wave_puts_the_producer_ahead_of_its_consumers() {
        let (b, c) = (PART_B.at(), PART_C.at());
        let phases = [b, c, 9, 7];
        let order = LightingOrder { producer: 7, a1: None, before_b: true, before_c: true };
        let mut out = [0u8, 1, 2, 3];
        order.arrange(&mut out, |i| Some(phases[i]));
        assert_eq!(out.map(|i| phases[usize::from(i)]), [7, c, 9, b]);
        let only_c = LightingOrder { producer: 7, a1: None, before_b: false, before_c: true };
        let mut out = [0u8, 1, 2, 3];
        only_c.arrange(&mut out, |i| Some(phases[i]));
        assert_eq!(out.map(|i| phases[usize::from(i)]), [b, 7, 9, c]);
        let mut out = [0u8, 1, 2, 3];
        order.arrange(&mut out, |i| (phases[i] != 7).then_some(phases[i]));
        assert_eq!(out, [0, 1, 2, 3], "a producer that waits takes no consumer's place");
    }

    #[test]
    fn a_thread_back_for_more_takes_the_producer_before_a_consumer() {
        let c = PART_C.at();
        let order = LightingOrder { producer: 7, a1: None, before_b: false, before_c: true };
        assert_eq!(order.pick(Some(c), 9, 0, Some(4), None), 4);
        assert_eq!(order.pick(Some(9), c, 3, Some(5), None), 5);
        assert_eq!(order.pick(Some(7), c, 3, None, None), 0);
        assert_eq!(order.pick(Some(9), c, 3, None, None), 3);
        assert_eq!(order.pick(Some(9), 8, 2, Some(5), None), 2);
        assert_eq!(order.pick(None, 8, 0, Some(5), None), 0);
    }

    #[test]
    fn a_thread_never_starts_c_ahead_of_a_queued_a1() {
        let source = 12;
        let c = PART_C.at();
        let order = four_way(source, false, true);
        assert_eq!(order.pick(Some(99), c, 1, None, Some(3)), 3);
        assert_eq!(order.pick(Some(c), 0, 0, None, Some(3)), 3);
        assert_eq!(order.pick(Some(source), c, 2, None, None), 0);
        assert_eq!(order.pick(Some(99), c, 1, Some(2), Some(3)), 2);
        assert_eq!(order.pick(Some(99), 77, 1, None, Some(3)), 1);
        assert_eq!(order.pick(Some(99), 0, 0, None, Some(3)), 0);
        let plain = four_way(source, false, false);
        assert_eq!(plain.pick(Some(99), c, 1, None, None), 1);
        assert!(!plain.is_a1(source));
    }

    #[test]
    fn the_order_lasts_while_a1_is_queued() {
        let source = 12;
        let four = |a2_in_flight, source, c_after_a1| {
            LightingOrder::while_queued(true, true, a2_in_flight, source, false, c_after_a1, Wait::Past46)
        };
        assert_eq!(four(true, source, true).unwrap().a1, Some(source));
        assert_eq!(four(false, source, true).unwrap().a1, Some(source));
        assert!(four(false, 0, true).is_none());
        assert!(four(false, source, false).is_none());
        assert_eq!(four(true, source, false).unwrap().a1, None);
        let three = |source| LightingOrder::while_queued(true, false, false, source, false, true, Wait::Past46);
        assert_eq!(three(source).unwrap().a1, None);
        assert_eq!(three(source).unwrap().producer, source);
        assert!(three(0).is_none());
        assert!(LightingOrder::while_queued(false, false, true, source, false, true, Wait::Past46).is_none());
        assert!(LightingOrder::while_queued(true, true, true, source, false, true, Wait::None).is_none());
    }

    #[test]
    fn a1_takes_the_first_credit_of_its_wave_and_no_more() {
        let source = 12;
        let (a2, b, c) = (PART_A2.at(), PART_B.at(), PART_C.at());
        let order = four_way(source, false, true);
        assert_eq!(order.a1, Some(source));
        let fifo = [
            (0xF0, 400, true),
            (0xF1, 300, true),
            (source, 5_000, true),
            (a2, 6_000, true),
            (b, 7_500, true),
            (c, 5_500, true),
            (76, 9_500, true),
            (25, 9_200, true),
            (78, 7_900, true),
        ];
        assert_eq!(planned(Some(&order), &fifo, 4), (4, vec![3, 7, 8, 9, 1, 2, 4, 5, 6]));
        let plain = four_way(source, false, false);
        assert_eq!(planned(Some(&plain), &fifo, 4), (4, vec![7, 8, 9, 5, 1, 2, 3, 4, 6]));
        assert_eq!(planned(None, &fifo, 4), (4, vec![7, 8, 9, 5, 1, 2, 3, 4, 6]));
        for ahead in 0..=7 {
            let (went, out) = planned(Some(&order), &fifo, ahead);
            assert_eq!(went, ahead.min(7), "ahead={ahead}");
            if ahead > 0 {
                assert_eq!(out[0], 3, "ahead={ahead}");
            }
            assert!(out[went..].is_sorted(), "ahead={ahead} out={out:?}");
            let mut all = out.clone();
            all.sort_unstable();
            assert_eq!(all, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
        }
        assert_eq!(planned(Some(&order), &fifo, 0), (0, vec![1, 2, 3, 4, 5, 6, 7, 8, 9]));
        let mut waits = fifo;
        waits[2].2 = false;
        assert_eq!(planned(Some(&order), &waits, 4), (4, vec![7, 8, 9, 5, 1, 2, 3, 4, 6]));
    }

    #[test]
    fn the_tasks_behind_a_wave_credits_keep_their_queued_order() {
        let source = 12;
        let (a2, b, c) = (PART_A2.at(), PART_B.at(), PART_C.at());
        let phases = [source, a2, b, c, 76, 25];
        let wave = |weights: [u32; 6]| -> Vec<(usize, u32, bool)> {
            phases.iter().zip(weights).map(|(&phase, weight)| (phase, weight, true)).collect()
        };
        let order = four_way(source, false, true);
        assert_eq!(planned(Some(&order), &wave([5_000, 6_000, 7_500, 8_000, 9_500, 9_200]), 4), (4, vec![1, 5, 6, 2, 3, 4]));
        let three = LightingOrder::while_queued(true, false, false, source, false, false, Wait::Past46).unwrap();
        assert_eq!(planned(Some(&three), &wave([5_000, 6_000, 7_500, 8_000, 400, 300]), 1), (1, vec![1, 2, 3, 4, 5, 6]));
        let weights = [5_000, 6_000, 7_500, 8_000, 9_500, 9_200];
        for a2_first in [false, true] {
            let order = four_way(source, a2_first, true);
            for n in 0..720usize {
                let mut left = weights.to_vec();
                let mut code = n;
                let permuted: [u32; 6] = std::array::from_fn(|j| {
                    let radix = 6 - j;
                    let at = code % radix;
                    code /= radix;
                    left.remove(at)
                });
                for ahead in 0..=6 {
                    let (went, out) = planned(Some(&order), &wave(permuted), ahead);
                    let at = |task| out.iter().position(|&t| t == task).unwrap();
                    let case = format!("a2_first={a2_first} weights={permuted:?} ahead={ahead} out={out:?}");
                    assert_eq!(went, ahead, "{case}");
                    assert_eq!(at(1), 0, "{case}");
                    assert!(at(2) < at(4), "{case}");
                    assert!(!a2_first || at(2) < at(3), "{case}");
                    assert!(out[went..].is_sorted(), "{case}");
                    let mut all = out.clone();
                    all.sort_unstable();
                    assert_eq!(all, [1, 2, 3, 4, 5, 6], "{case}");
                }
            }
        }
    }

    #[test]
    fn only_the_producers_are_raised_unless_every_part_is_asked() {
        let running = |part, tier| Running { part, tier, started: 0 };
        assert!(running(Part::LightA2, 4).raised(false));
        assert!(!running(Part::LightA, 4).raised(false));
        assert!(running(Part::LightA, 3).raised(false));
        assert!(!running(Part::LightB, 3).raised(false));
        assert!(running(Part::LightB, 4).raised(true));
        assert!(running(Part::LightA, 4).raised(true));
        assert!(!running(Part::LightC, 4).raised(true));
        assert!(!running(Part::P11A, 0).raised(true));
    }

    #[test]
    fn only_the_threaded_phases_queued_before_are_waited_for() {
        let phases = [0x08u64, 0x24, 0x24, 0x0B, 0x24].map(|id| [0, 0, 0, id << 32]);
        let mut flags = [1u32; 0x60];
        let mut list = [0usize; 0x540 / 8];
        for (k, phase) in phases.iter().enumerate() {
            list[0x50 / 8 + 1 + k] = phase.as_ptr() as usize;
        }
        let before = |list: &[usize; 0x540 / 8], id: u32| unsafe {
            let at = list.as_ptr() as usize;
            PhaseRing::of(at).threaded_before(at, 3, id).collect::<Vec<_>>()
        };
        assert!(before(&list, 0x24).is_empty(), "no table of the phases' threads");
        list[0x530 / 8] = flags.as_ptr() as usize;
        assert_eq!(before(&list, 0x24), [1, 2].map(|k: usize| phases[k].as_ptr() as usize));
        flags[0x24] = 0x8000_0000;
        list[0x530 / 8] = flags.as_ptr() as usize;
        assert!(before(&list, 0x24).is_empty(), "a phase of the main thread has ended before the next ones start");
    }

    #[test]
    fn the_list_is_cleared_when_the_last_part_ends() {
        let list = ListClear::new();
        let mut count = 5u32;
        let at = &raw mut count;
        let read = || unsafe { at.read() };
        list.shared_by(2);
        list.put_off(at as usize);
        unsafe { list.part_ended() };
        assert_eq!(read(), 5, "the part that still runs finds the list as the title leaves it");
        unsafe { list.part_ended() };
        assert_eq!(read(), 0);

        unsafe { at.write(3) };
        list.shared_by(2);
        unsafe { list.part_ended() };
        list.put_off(at as usize);
        assert_eq!(read(), 3);
        unsafe { list.part_ended() };
        assert_eq!(read(), 0);

        unsafe { at.write(3) };
        list.shared_by(2);
        unsafe { list.part_ended() };
        unsafe { list.part_ended() };
        assert_eq!(read(), 3, "no clear asked, none made");
    }

    #[test]
    fn switch_values_read_as_shipped() {
        assert!(!opted_in(None));
        assert!(opted_in(Some(" On ")));
        assert!(!opted_in(Some("2")));
        assert!(kept_on(None));
        assert!(!kept_on(Some(" OFF ")));
        assert_eq!(Wait::read(None), Wait::Past46);
        assert_eq!(Wait::read(Some("full")), Wait::Full);
        assert_eq!(Wait::read(Some(" 47 ")), Wait::Past47);
        assert_eq!(Wait::read(Some("none")), Wait::None);
    }

    #[test]
    fn the_phase_11_split_needs_an_explicit_opt_in() {
        for value in ["", "0", "false", "off", "NO", "auto", "2"] {
            assert!(!opted_in(Some(value)), "{value:?}");
        }
        for value in ["1", "true", " ON ", "Yes"] {
            assert!(opted_in(Some(value)), "{value:?}");
        }
    }
}
