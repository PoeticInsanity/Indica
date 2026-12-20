// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod parts;
mod sites;
mod sync;

use std::cell::{Cell, UnsafeCell};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use super::schedule::CallSite;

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
    a1_first: bool,
    c_after_a1: bool,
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
        let lighting = kept_on(var("COROQ_LIGHTING_SPLIT").as_deref());
        let sync = Wait::read(var("COROQ_LIGHTING_3WAY_SYNC").as_deref());
        let three_way = lighting && sync != Wait::None && kept_on(var("COROQ_LIGHTING_SPLIT_3WAY").as_deref());
        let four_way = three_way && kept_on(var("COROQ_LIGHTING_SPLIT_4WAY").as_deref());
        Switches {
            lighting,
            three_way,
            four_way,
            p11: kept_on(var("COROQ_P11_SPLIT").as_deref()),
            sync,
            a2_first: kept_on(var("COROQ_SUBRENDER_A2_FIRST").as_deref()),
            a1_first: kept_on(var("COROQ_SUBRENDER_A1_FIRST").as_deref()),
            c_after_a1: kept_on(var("COROQ_LIGHTING_4WAY_C_AFTER_A1").as_deref()),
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

    pub(super) fn ready(self) -> bool {
        self != Self::P11B || sync::p11_ready()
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

static LIGHT_SOURCE: AtomicUsize = AtomicUsize::new(0);
static P11_SOURCE: AtomicUsize = AtomicUsize::new(0);
static LIGHT_TIER: AtomicU8 = AtomicU8::new(0);
static LIGHT_IN_FLIGHT: AtomicU32 = AtomicU32::new(0);
static P11_IN_FLIGHT: AtomicU32 = AtomicU32::new(0);
static LIGHT_UNDRAINED: AtomicU64 = AtomicU64::new(0);
static P11_UNDRAINED: AtomicU64 = AtomicU64::new(0);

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

fn release(in_flight: &AtomicU32, bit: u32) {
    in_flight.fetch_and(!bit, Ordering::Release);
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
    let part = claim_part(phase)?;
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
        }
    }
    sync::BLOCKED_US.with(|b| b.set(0));
    let started = if switches().profile { sync::now_us() } else { 0 };
    Some(Running { part, tier, started })
}

pub(super) fn end(running: Running) -> u64 {
    let Running { part, tier, started } = running;
    let blocked = match part {
        Part::LightB | Part::LightC => sync::BLOCKED_US.with(Cell::get),
        _ => 0,
    };
    match part {
        Part::P11A | Part::P11B => {
            if part == Part::P11A {
                sync::p11_signal();
            }
            P11_ROLE.with(|r| r.set(0));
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
            LIGHT_ROLE.with(|r| r.set(0));
            LIGHT_PART_TIER.with(|t| t.set(0));
            let bit = match part {
                Part::LightA => LIGHT_A_BIT,
                Part::LightA2 => LIGHT_A2_BIT,
                Part::LightB => LIGHT_B_BIT,
                _ => LIGHT_C_BIT,
            };
            release(&LIGHT_IN_FLIGHT, bit);
        }
    }
    if started != 0 {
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
            "lighting split over 120 frames (COROQ_LIGHTING_PROF): A {:.2} ms, A2 {:.2} ms, B {:.2} ms \
             (waited {:.2} ms), C {:.2} ms (waited {:.2} ms)",
            ms(&sync::PROFILE_A_US),
            ms(&sync::PROFILE_A2_US),
            ms(&sync::PROFILE_B_US),
            ms(&sync::PROFILE_B_WAIT_US),
            ms(&sync::PROFILE_C_US),
            ms(&sync::PROFILE_C_WAIT_US)
        );
    }
    if part == Part::P11A && (sync::PROFILE_P11_FRAMES.fetch_add(1, Ordering::Relaxed) + 1) % 120 == 0 {
        tracing::info!(
            "phase 11 split over 120 frames (COROQ_LIGHTING_PROF): A {:.2} ms, B {:.2} ms",
            ms(&sync::PROFILE_P11_A_US),
            ms(&sync::PROFILE_P11_B_US)
        );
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

    unsafe fn usable(&self, list: usize, room: usize, flag: usize) -> Option<usize> {
        unsafe {
            let write = self.write.read() as usize;
            let count = self.count.read() as usize;
            if count < 4 || count + room > 121 || (self.read + count) % 128 != write % 128 {
                return None;
            }
            let flags = ((list + 0x530) as *const usize).read();
            if flags == 0 || ((flags + flag * 4) as *const u32).read() == 0x8000_0000 {
                return None;
            }
            Some(count)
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
        sync::light_reset(four && s.c_after_a1);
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
        sync::p11_reset(ready);
        P11_SOURCE.store(source, Ordering::Release);
        P11_B.write(parts::p11_b as *const () as usize, this, argument, 0x0B);
        ring.insert_after(k, count, &[P11_B.at()]);
        FRAME_P11
    }
}

pub(super) fn before_phases(list: usize) {
    let base = base();
    if !placed() || base == 0 || list == 0 {
        return;
    }
    let mut frame = 0;
    if LIGHT_PLACED.load(Ordering::Acquire) {
        frame |= inject_lighting(list, base);
    }
    if P11_PLACED.load(Ordering::Acquire) {
        frame |= inject_p11(list, base);
    }
    FRAME.store(frame, Ordering::Release);
}

pub(super) fn after_phases() {
    FRAME.store(0, Ordering::Release);
}

pub(super) struct LightingOrder {
    producer: usize,
    before_b: bool,
    before_c: bool,
}

impl LightingOrder {
    pub(super) fn current() -> Option<Self> {
        if !placed() {
            return None;
        }
        let frame = FRAME.load(Ordering::Acquire);
        let (three, four) = (frame & FRAME_THREE != 0, frame & FRAME_FOUR != 0);
        if !three || (four && LIGHT_IN_FLIGHT.load(Ordering::Acquire) & LIGHT_A2_BIT == 0) {
            return None;
        }
        let producer = if four { PART_A2.at() } else { LIGHT_SOURCE.load(Ordering::Acquire) };
        let before_b = four && switches().a2_first;
        let before_c = switches().sync != Wait::None;
        (producer != 0 && (before_b || before_c)).then_some(Self { producer, before_b, before_c })
    }

    pub(super) fn is_producer(&self, phase: usize) -> bool {
        phase == self.producer
    }

    fn is_consumer(&self, phase: usize) -> bool {
        (self.before_b && phase == PART_B.at()) || (self.before_c && phase == PART_C.at())
    }

    pub(super) fn order(&self, ready: impl Iterator<Item = (usize, usize)>, mut swap: impl FnMut(usize, usize)) {
        let (mut producer, mut b, mut c) = (None, None, None);
        for (k, phase) in ready {
            if phase == self.producer {
                producer = Some(k);
            } else if self.before_b && phase == PART_B.at() {
                b = Some(k);
            } else if self.before_c && phase == PART_C.at() {
                c = Some(k);
            }
        }
        let Some(mut producer) = producer else {
            return;
        };
        for consumer in [b, c].into_iter().flatten() {
            if consumer < producer {
                swap(consumer, producer);
                producer = consumer;
            }
        }
    }

    pub(super) fn pick(&self, ready_head: Option<usize>, best_phase: usize, pick: usize, producer: Option<usize>) -> usize {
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

pub(super) fn first_in_wave() -> Option<usize> {
    if !placed() || !switches().a1_first || FRAME.load(Ordering::Acquire) & FRAME_FOUR == 0 {
        return None;
    }
    let source = LIGHT_SOURCE.load(Ordering::Acquire);
    (source != 0).then_some(source)
}

pub(super) fn wanted(build: &str, run_phases: usize) -> bool {
    let s = switches();
    (s.lighting || s.p11) && build.eq_ignore_ascii_case(sites::RETAIL) && run_phases == sites::RETAIL_RUN_PHASES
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
    super::schedule::place_group(sites, read, place, undo)
}

pub(super) fn install(base: usize, build: &str, run_phases: usize, run_task_placed: bool, phases_detoured: bool) {
    let s = switches();
    tracing::info!(
        "render phases: lighting split {} (COROQ_LIGHTING_SPLIT, on by default; COROQ_LIGHTING_SPLIT_3WAY {}, \
         COROQ_LIGHTING_SPLIT_4WAY {}, COROQ_LIGHTING_3WAY_SYNC {:?}), phase 11 split {} (COROQ_P11_SPLIT, on by default)",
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
                    ],
                )
            })
        };
        match placed {
            Ok(()) => {
                P11_PLACED.store(true, Ordering::Release);
                tracing::info!("render phases: phase 11 split placed (A to marker 0x6c, B from 0x6d)");
            }
            Err(why) => tracing::warn!("render phases: phase 11 left whole: {why}"),
        }
    }
}

fn install_lighting(base: usize, s: &Switches) {
    let two = unsafe {
        sites::verify(base, &sites::LIGHT_2WAY_CHECKS)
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
        "render phases: lighting split placed in {} ways (part C waits {:?}, and for A1 in four ways: {}, \
         COROQ_LIGHTING_4WAY_C_AFTER_A1; A2 ahead of B: {}, COROQ_SUBRENDER_A2_FIRST; A1 first in its wave: {}, \
         COROQ_SUBRENDER_A1_FIRST; each part's viewport its own, mirror weights carried to B)",
        if four { 4 } else if three { 3 } else { 2 },
        s.sync,
        s.c_after_a1,
        s.a2_first,
        s.a1_first
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_puts_the_producer_ahead_of_its_consumers() {
        let (b, c) = (PART_B.at(), PART_C.at());
        let order = LightingOrder { producer: 7, before_b: true, before_c: true };
        let mut tasks = vec![b, c, 9, 7];
        let ready: Vec<(usize, usize)> = tasks.iter().copied().enumerate().collect();
        order.order(ready.into_iter(), |x, y| tasks.swap(x, y));
        assert_eq!(tasks, [7, c, 9, b]);
        let only_c = LightingOrder { producer: 7, before_b: false, before_c: true };
        let mut tasks = vec![b, c, 9, 7];
        let ready: Vec<(usize, usize)> = tasks.iter().copied().enumerate().collect();
        only_c.order(ready.into_iter(), |x, y| tasks.swap(x, y));
        assert_eq!(tasks, [b, 7, 9, c]);
    }

    #[test]
    fn a_thread_back_for_more_takes_the_producer_before_a_consumer() {
        let c = PART_C.at();
        let order = LightingOrder { producer: 7, before_b: false, before_c: true };
        assert_eq!(order.pick(Some(c), 9, 0, Some(4)), 4);
        assert_eq!(order.pick(Some(9), c, 3, Some(5)), 5);
        assert_eq!(order.pick(Some(7), c, 3, None), 0);
        assert_eq!(order.pick(Some(9), c, 3, None), 3);
        assert_eq!(order.pick(Some(9), 8, 2, Some(5)), 2);
        assert_eq!(order.pick(None, 8, 0, Some(5)), 0);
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
}
