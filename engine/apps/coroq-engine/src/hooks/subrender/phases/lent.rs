// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use coroq_game::mips::GuestCall;
use coroq_game::subrender::{LentContexts, RecordingThreadPatch};
use coroq_hle::diag::turns::Turns;

use super::super::{BUILT, CONTEXTS, switched_off};
use super::schedule::CallSite;

const LENT: &str = "COROQ_ASYNC_LENT";
static TURNS: Turns = Turns::of(LENT);

const TAGS: u8 = 0x3F;
const COMPANION: usize = 0x12188;
const GRAPHICS_OF: usize = 8;
const KEY: usize = 0x2C;
const THREAD_CONTEXT: usize = 0x1108;
const WITHOUT: u32 = u32::MAX;
const ALWAYS: u32 = 1 << 31;
const GO_ON: [u8; 6] = [0x31, 0xC9, 0x0F, 0x1F, 0x40, 0x00];
const OTHER_KINDS: &str = "the kinds of asynchronous work start in another way";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::hooks::subrender) enum Asked {
    Nothing,
    All,
    Only(u32),
}

impl Asked {
    fn read(text: &str) -> Option<Self> {
        match text.trim() {
            "" | "0" => Some(Self::Nothing),
            "1" => Some(Self::All),
            mask => {
                let kinds = u32::from_str_radix(mask.strip_prefix("0x")?, 16).ok()?;
                (kinds != 0 && kinds & ALWAYS == 0).then_some(Self::Only(kinds))
            }
        }
    }

    pub(in crate::hooks::subrender) fn by_the_switch() -> Self {
        let Ok(text) = std::env::var(LENT) else {
            return Self::Nothing;
        };
        Self::read(&text).unwrap_or_else(|| {
            tracing::warn!("recording threads: {LENT}={text} is neither 1 nor a mask such as 0x40; async compute stays off");
            Self::Nothing
        })
    }
}

struct Unfinished {
    key: u32,
    holds: bool,
}

struct Counts {
    runs: u64,
    loans: u64,
    at_once: usize,
    waits: u64,
    waited: Duration,
    urgent: Duration,
    longest: Duration,
    left: u64,
}

struct State {
    made: usize,
    free: Vec<usize>,
    unfinished: Vec<Unfinished>,
    next: u32,
    urgent: u32,
    counts: Counts,
}

impl State {
    fn may_take(&self, key: u32, urgent: bool) -> bool {
        match self.unfinished.first() {
            Some(first) if first.key < key => self.free.len() > usize::from(!first.holds) && (urgent || self.urgent == 0),
            _ => !self.free.is_empty(),
        }
    }
}

struct Pool {
    state: Mutex<State>,
    changed: Condvar,
}

static POOL: Pool = Pool::new();

impl Pool {
    const fn new() -> Pool {
        let counts = Counts {
            runs: 0,
            loans: 0,
            at_once: 0,
            waits: 0,
            waited: Duration::ZERO,
            urgent: Duration::ZERO,
            longest: Duration::ZERO,
            left: 0,
        };
        let state = State { made: 0, free: Vec::new(), unfinished: Vec::new(), next: 0, urgent: 0, counts };
        Pool { state: Mutex::new(state), changed: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn made(&self) -> usize {
        self.lock().made
    }

    fn add(&self, context: usize) {
        let mut state = self.lock();
        state.made += 1;
        state.free.push(context);
    }

    fn run_starts(&self) {
        let mut state = self.lock();
        state.counts.runs += 1;
        state.counts.left += state.unfinished.len() as u64;
        state.unfinished.clear();
        state.next = 0;
    }

    fn queue(&self) -> u32 {
        let mut state = self.lock();
        let key = state.next;
        state.next += 1;
        state.unfinished.push(Unfinished { key, holds: false });
        key
    }

    fn free_for(&self, key: u32) -> bool {
        key == WITHOUT || self.lock().may_take(key, false)
    }

    fn take(&self, key: u32, urgent: bool) -> Option<usize> {
        let mut state = self.lock();
        if state.made == 0 {
            return None;
        }
        if !state.may_take(key, urgent) {
            let started = Instant::now();
            state.counts.waits += 1;
            state.urgent += u32::from(urgent);
            state = self.changed.wait_while(state, |state| !state.may_take(key, urgent)).unwrap_or_else(PoisonError::into_inner);
            state.urgent -= u32::from(urgent);
            let waited = started.elapsed();
            let counts = &mut state.counts;
            counts.waited += waited;
            counts.longest = counts.longest.max(waited);
            if urgent {
                counts.urgent += waited;
                self.changed.notify_all();
            }
        }
        let context = state.free.pop()?;
        if let Some(task) = state.unfinished.iter_mut().find(|task| task.key == key) {
            task.holds = true;
        }
        let out = state.made - state.free.len();
        state.counts.loans += 1;
        state.counts.at_once = state.counts.at_once.max(out);
        Some(context)
    }

    fn give_back(&self, key: u32, context: usize) {
        let mut state = self.lock();
        state.free.push(context);
        state.unfinished.retain(|task| task.key != key);
        drop(state);
        self.changed.notify_all();
    }

    unsafe fn lend(&self, task: usize, graphics: usize, urgent: bool) -> Option<Loan> {
        let key = unsafe { ((task + KEY) as *const u32).read() };
        if key == WITHOUT {
            return None;
        }
        let context = self.take(key, urgent)?;
        unsafe {
            tie(graphics, context);
            tie(context, graphics);
        }
        Some(Loan { key, context, graphics })
    }

    unsafe fn end(&self, loan: Loan) {
        unsafe {
            tie(loan.graphics, 0);
            tie(loan.context, 0);
        }
        self.give_back(loan.key, loan.context);
    }

    fn said(&self) -> Option<String> {
        let state = self.lock();
        let c = &state.counts;
        let a_run = |time: Duration| time.as_secs_f64() * 1000.0 / c.runs.max(1) as f64;
        (c.loans != 0).then(|| {
            format!(
                "render phases: {} async contexts lent {} times in {} runs, {} at once at most; {} loans waited, {:.2} ms a run \
                 ({:.2} for the critical phases), {:.2} ms the longest; {} left at the start of a run",
                state.made,
                c.loans,
                c.runs,
                c.at_once,
                c.waits,
                a_run(c.waited),
                a_run(c.urgent),
                c.longest.as_secs_f64() * 1000.0,
                c.left
            )
        })
    }
}

unsafe fn tie(context: usize, companion: usize) {
    unsafe { ((context + COMPANION) as *mut usize).write(companion) };
}

#[derive(Clone, Copy)]
pub(super) struct Loan {
    key: u32,
    pub(super) context: usize,
    graphics: usize,
}

struct Lender {
    base: usize,
    table: &'static LentContexts,
    most: usize,
    phase_function: usize,
    phase_id: usize,
    make: extern "system" fn(usize) -> usize,
    fill: extern "system" fn(usize, usize, u32, u32, u32),
    copy: extern "system" fn(),
}

static LENDER: OnceLock<Lender> = OnceLock::new();
static ON: AtomicBool = AtomicBool::new(false);

fn lender() -> &'static Lender {
    LENDER.get().expect("the lender is kept before any call is redirected")
}

fn uses(phases: &[(usize, u32)], base: usize, function: usize) -> Option<u32> {
    let mut at = function;
    for _ in 0..8 {
        if let Some(&(_, kinds)) = phases.iter().find(|&&(rva, _)| base + rva == at) {
            return Some(kinds);
        }
        let [jump, b1, b2, b3, b4] = unsafe { (at as *const [u8; 5]).read_unaligned() };
        if jump != 0xE9 {
            return None;
        }
        at = (at + 5).wrapping_add_signed(i32::from_le_bytes([b1, b2, b3, b4]) as isize);
    }
    None
}

fn gets_one(own: u32, kinds: u32) -> bool {
    own & (kinds | ALWAYS) != 0
}

fn tell_unknown(rva: usize, id: u32) {
    static TOLD: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    if !told.contains(&rva) {
        told.push(rva);
        tracing::warn!("render phases: phase {id} (title+{rva:#x}) is not one looked at for asynchronous work; a context is lent to it");
    }
}

impl Lender {
    fn of(s: &'static RecordingThreadPatch, base: usize, threads: usize) -> Lender {
        let to = |call: &GuestCall| base + site("", *call).target();
        let table = &s.lent;
        unsafe {
            Lender {
                base,
                table,
                most: room_beside(threads).0,
                phase_function: s.phases.phase_function,
                phase_id: s.phases.phase_id,
                make: std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(to(&table.create)),
                fill: std::mem::transmute::<usize, extern "system" fn(usize, usize, u32, u32, u32)>(to(&table.queue)),
                copy: std::mem::transmute::<usize, extern "system" fn()>(to(&table.copy)),
            }
        }
    }

    unsafe fn make(&self, pool: &Pool, descriptor: usize) -> usize {
        if pool.made() >= self.most {
            return 0;
        }
        let context = (self.make)(descriptor);
        if context != 0 {
            unsafe {
                tie(((descriptor + GRAPHICS_OF) as *const usize).read(), 0);
                tie(context, 0);
            }
            pool.add(context);
        }
        context
    }

    fn frame_kinds(&self) -> *mut u32 {
        (self.base + self.table.frame_kinds) as *mut u32
    }

    fn set_switch(&self, on: bool) {
        unsafe { ((self.base + self.table.switch) as *mut u8).write_volatile(u8::from(on)) };
    }

    unsafe fn fill(&self, pool: &Pool, slot: usize, phase: usize, key: u32, index: u32, counter: u32) {
        (self.fill)(slot, phase, key, index, counter);
        let key = if unsafe { self.lends(pool, phase) } { pool.queue() } else { WITHOUT };
        unsafe { ((slot + KEY) as *mut u32).write(key) };
    }

    unsafe fn lends(&self, pool: &Pool, phase: usize) -> bool {
        let kinds = unsafe { self.frame_kinds().read_volatile() };
        if kinds == 0 {
            return false;
        }
        if pool.made() == 0 {
            self.set_switch(false);
            unsafe { self.frame_kinds().write_volatile(0) };
            tracing::warn!("recording threads: the title made no asynchronous context; async compute is off again");
            return false;
        }
        let function = unsafe { ((phase + self.phase_function) as *const usize).read() };
        match uses(self.table.phases, self.base, function) {
            Some(own) => gets_one(own, kinds),
            None => {
                tell_unknown(function.wrapping_sub(self.base), unsafe { ((phase + self.phase_id) as *const u32).read() });
                true
            }
        }
    }
}

extern "system" fn make_context(descriptor: usize) -> usize {
    unsafe { lender().make(&POOL, descriptor) }
}

extern "system" fn fill_task(slot: usize, phase: usize, key: u32, index: u32, counter: u32) {
    let lender = lender();
    if on() {
        unsafe { lender.fill(&POOL, slot, phase, key, index, counter) };
    } else {
        (lender.fill)(slot, phase, key, index, counter);
    }
}

extern "system" fn copy_kinds() {
    let lender = lender();
    (lender.copy)();
    if on() && POOL.made() != 0 {
        lender.set_switch(TURNS.on());
    }
}

pub(super) fn on() -> bool {
    ON.load(Acquire)
}

pub(super) fn run_starts() {
    if on() {
        POOL.run_starts();
    }
}

pub(super) fn free_for(task: usize) -> bool {
    !on() || POOL.free_for(unsafe { ((task + KEY) as *const u32).read() })
}

pub(super) fn lend(task: usize, graphics: usize, urgent: bool) -> Option<Loan> {
    unsafe { POOL.lend(task, graphics, urgent) }
}

pub(super) fn end(loan: Loan) {
    unsafe {
        ((crate::hooks::title_tls_block() + THREAD_CONTEXT) as *mut usize).write(0);
        POOL.end(loan);
    }
}

pub(super) fn log() {
    if let Some(said) = on().then(|| POOL.said()).flatten() {
        tracing::info!("{said}");
    }
}

fn room_beside(threads: usize) -> (usize, u8) {
    (CONTEXTS - 1 - threads, TAGS & (TAGS << (threads - BUILT)))
}

fn site(name: &'static str, call: GuestCall) -> CallSite {
    CallSite { name, rva: call.rva, bytes: call.bytes }
}

fn title_kinds(old: &[u8]) -> Option<u32> {
    match *old {
        [0xB8, a, b, c, d, 0x89, ..] => Some(u32::from_le_bytes([a, b, c, d])),
        _ => None,
    }
}

fn with_kinds_only(old: &[u8], kinds: u32) -> Option<Vec<u8>> {
    let &[0xB8, _, _, _, _, 0x89, ref rest @ ..] = old else {
        return None;
    };
    Some([&[0xB8][..], &kinds.to_le_bytes(), &[0x89], rest].concat())
}

fn with_none_added_but(old: &[u8], kinds: u32) -> Option<Vec<u8>> {
    let &[0x80, 0x0D, ref place @ .., added] = old else {
        return None;
    };
    (place.len() == 4).then(|| [&[0x80, 0x0D][..], place, &[added & kinds.to_le_bytes()[0]]].concat())
}

fn place_all(s: &RecordingThreadPatch, base: usize, threads: usize, kinds: u32) -> Result<(), String> {
    let table = &s.lent;
    let mut tags = table.tags.old.to_vec();
    *tags.last_mut().ok_or("the tags of the asynchronous contexts have no code")? = room_beside(threads).1;
    let off = switched_off(s.async_compute.old);
    let only = with_kinds_only(s.async_kinds.old, kinds).ok_or(OTHER_KINDS)?;
    let added = with_none_added_but(table.kinds_added.old, kinds).ok_or("the kinds of asynchronous work are added to in another way")?;
    let edits = [
        (base + table.tags.rva, table.tags.old, &tags[..]),
        (base + table.created.rva, table.created.old, &GO_ON[..]),
        (base + s.async_compute.rva, &off[..], s.async_compute.old),
        (base + s.async_kinds.rva, s.async_kinds.old, &only[..]),
        (base + table.kinds_added.rva, table.kinds_added.old, &added[..]),
    ];
    for &(at, old, _) in &edits {
        if unsafe { std::slice::from_raw_parts(at as *const u8, old.len()) } != old {
            return Err(format!("title+{:#x} holds other code", at - base));
        }
    }
    super::place(
        base,
        &[
            (site("the making of an asynchronous context", table.create), make_context as *const () as usize),
            (site("the filling of a task", table.queue), fill_task as *const () as usize),
            (site("the copy of a frame's kinds of asynchronous work", table.copy), copy_kinds as *const () as usize),
        ],
    )?;
    unsafe { coroq_loader::patch_all(&edits) }.map_err(|e| e.to_string())
}

fn kinds_kept(s: &RecordingThreadPatch, kinds: Option<u32>) -> Result<u32, String> {
    let asked = kinds.or_else(|| title_kinds(s.async_kinds.old)).ok_or(OTHER_KINDS)?;
    let (kept, refused) = (asked & s.lent.safe, asked & !s.lent.safe);
    if refused != 0 {
        tracing::warn!(
            "recording threads: {LENT} leaves out the kinds of work {refused:#x}: phases that get no context ask for them or wait for \
             them, and the title would stand still"
        );
    }
    if kept == 0 {
        return Err(format!("{LENT} is left without a kind of work"));
    }
    Ok(kept)
}

pub(in crate::hooks::subrender) fn install(
    s: &'static RecordingThreadPatch,
    base: usize,
    threads: usize,
    kinds: Option<u32>,
) -> Result<(), String> {
    if coroq_hle::settings::async_compute_refused() {
        return Err("the settings refuse async compute".to_owned());
    }
    if !super::RUNS_THE_TASKS.load(Acquire) {
        return Err("the task runner's call is not redirected".to_owned());
    }
    if super::split::placed() {
        return Err("the lighting is split in parts".to_owned());
    }
    let kinds = kinds_kept(s, kinds)?;
    let lender = Lender::of(s, base, threads);
    let most = lender.most;
    LENDER.set(lender).map_err(|_| "async contexts are already lent".to_owned())?;
    place_all(s, base, threads, kinds)?;
    ON.store(true, Release);
    tracing::info!(
        "recording threads: async compute on beside {threads} threads, {most} contexts lent to the phases that use them, kinds of \
         work {kinds:#x} only ({LENT})"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::title_image;

    const FIRST_TAG: usize = 5;
    const SWITCH: usize = 0xA94_3959;
    const LIGHTING: usize = 0x15B_4AA0;
    const STRUCTURES: usize = 0x93_CD10;
    const SHADOWS: usize = 0x111_C540;
    const SLOT: usize = 0x30;

    fn table() -> &'static RecordingThreadPatch {
        coroq_game::hooks::find_build_hooks(title_image::BUILD).and_then(|h| h.subrender).unwrap()
    }

    #[test]
    fn the_switch_asks_for_every_kind_or_for_some() {
        let read = ["", "0", "1", " 0x40 ", "0xDE4F", "0x0", "2", "yes", "0x", "0x80000000"].map(Asked::read);
        let asked = [Asked::Nothing, Asked::Nothing, Asked::All, Asked::Only(0x40), Asked::Only(0xDE4F)].map(Some);
        assert_eq!(read[..5], asked);
        assert_eq!(read[5..], [None; 5]);
    }

    #[test]
    fn the_contexts_lent_fill_the_title_s_twelve_and_keep_clear_of_the_threads_slots() {
        for (threads, most) in [(6, 5), (7, 4), (8, 3), (9, 2), (10, 1)] {
            let (contexts, tags) = room_beside(threads);
            assert_eq!((contexts, tags.count_ones() as usize), (most, most), "{threads} threads");
            assert_eq!(1 + threads + contexts, CONTEXTS);
            assert_eq!(FIRST_TAG + tags.trailing_zeros() as usize, threads, "slots 0 to {} are the threads'", threads - 1);
            assert_eq!(tags | TAGS, TAGS);
        }
    }

    #[test]
    fn every_place_holds_the_title_s_code_and_aims_where_it_is_read() {
        let s = table();
        let t = &s.lent;
        for site in [&t.tags, &t.created, &t.kinds_added, &s.async_compute, &s.async_kinds] {
            title_image::assert_holds(site.rva, site.old);
        }
        for call in [&t.create, &t.queue, &t.copy] {
            title_image::assert_holds(call.rva, &call.bytes);
        }
        assert_eq!([&t.create, &t.queue, &t.copy].map(|call| site("", *call).target()), [0x591_89E0, 0x55C_C030, 0x262_9530]);
        assert_eq!(t.create.rva + 5, t.created.rva);
        assert_eq!(t.tags.old.last(), Some(&TAGS));
        assert_eq!(title_image::aims_at(t.tags.rva, t.tags.old, 2, 1), 0x75E_7C15);
        assert_eq!(title_image::aims_at(t.created.rva, t.created.old, 2, 0), SWITCH);
        assert_eq!(title_image::aims_at(s.async_compute.rva, s.async_compute.old, 2, 1), t.switch);
        assert_eq!(t.switch, SWITCH);
        assert_eq!(title_image::aims_at(s.async_kinds.rva, s.async_kinds.old, 7, 0) + 4, t.frame_kinds);
        assert_eq!(title_image::aims_at(t.kinds_added.rva, t.kinds_added.old, 2, 1) + 4, t.frame_kinds);
        title_image::assert_holds(0x262_9530, &[0x31, 0xC0, 0x80, 0x3D]);
        title_image::assert_aims(&[(t.switch, 0x262_9534, 1), (t.frame_kinds, 0x262_9543, 0)]);
    }

    #[test]
    fn a_thread_without_a_context_is_made_all_the_same() {
        assert_eq!(GO_ON.len(), table().lent.created.old.len());
        let code = [&[0x48, 0x89, 0xC8, 0xB1, 0x01][..], &GO_ON, &[0x48, 0xC1, 0xE1, 0x20, 0x48, 0x09, 0xC8, 0xC3]].concat();
        let made: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(title_image::runnable(&code)) };
        assert_eq!([0, 0x1234].map(|context| made(context)), [0, 0x1234]);
    }

    #[test]
    fn only_the_kinds_asked_are_left() {
        let old = table().async_kinds.old;
        let new = with_kinds_only(old, 0x842).unwrap();
        assert_eq!(new[..5], [0xB8, 0x42, 0x08, 0, 0]);
        assert_eq!(new[5..], old[5..]);
        assert_eq!(with_kinds_only(table().async_compute.old, 0x40), None);
    }

    #[test]
    fn no_phase_waits_without_a_context_for_the_kinds_that_are_safe() {
        const WAITS: [(usize, u32); 13] = [
            (0x15B_4AB0, 0x824E),
            (0xCE_F7F0, 0x6A02),
            (0x130_4DE0, 0x4402),
            (0x6B_6710, 0x47),
            (0xD2_9A00, 0x46),
            (0xC4_CE60, 0x246),
            (0xA8_DD10, 0x202),
            (0x93_CD10, 0x42),
            (0xD3_AC70, 0xA2),
            (0x47_DF70, 0x2),
            (0x7E_8BF0, 0x800),
            (0x32B_1100, 0x20),
            (0x111_C550, 0x2),
        ];
        let s = table();
        let stuck = |kinds: u32| {
            WAITS.iter().any(|&(rva, waits)| {
                let (_, own) = s.lent.phases.iter().find(|&&(known, _)| known == rva).unwrap();
                waits & kinds != 0 && !gets_one(*own, kinds)
            })
        };
        let title = title_kinds(s.async_kinds.old).unwrap();
        assert_eq!((title, title & s.lent.safe), (0xDE4F, s.lent.safe));
        assert_eq!((0..=title).filter(|kinds| kinds & !s.lent.safe == 0 && stuck(*kinds)).count(), 0);
        for kind in [0x1, 0x2, 0x20, 0x40, 0x200, 0x800, 0x2000, 0x4000] {
            assert!(stuck(kind) && kind & s.lent.safe == 0, "{kind:#x}");
        }
        assert!(stuck(title) && stuck(0xDE0F) && stuck(0x5C00));
        assert_eq!(title_kinds(s.async_compute.old), None);
    }

    #[test]
    fn only_the_kinds_that_are_safe_are_kept() {
        let kept = |kinds| kinds_kept(table(), kinds).ok();
        assert_eq!([None, Some(0xDE0F), Some(0x404), Some(0x8042)].map(kept), [0x840C, 0x840C, 0x404, 0x8000].map(Some));
        assert_eq!([0x1, 0x2, 0x40, 0x5842].map(|kinds| kept(Some(kinds))), [None; 4]);
    }

    #[test]
    fn the_title_adds_no_kind_to_those_that_are_kept() {
        const MOVES_ON: usize = 9;
        let old = table().lent.kinds_added.old;
        let left = |old: &[u8], kinds: u32| {
            let mut code = [old, &[0x8B, 0x05, 3, 0, 0, 0, 0xC3, 0, 0][..], &kinds.to_le_bytes()].concat();
            code[2..6].copy_from_slice(&(MOVES_ON as i32).to_le_bytes());
            let run: extern "system" fn() -> u32 = unsafe { std::mem::transmute(title_image::runnable(&code)) };
            run()
        };
        assert_eq!([0x840C, 0xDE4F].map(|kinds| left(old, kinds)), [0x844E, 0xDE4F]);
        for kinds in [0x840C, 0x404, 0x8000, 0x40, 0x2, 0xDE4F] {
            assert_eq!(left(&with_none_added_but(old, kinds).unwrap(), kinds), kinds, "{kinds:#x}");
        }
        assert_eq!(with_none_added_but(table().async_kinds.old, 0x840C), None);
    }

    #[test]
    fn everything_is_placed_or_nothing_is() {
        let s = table();
        let t = &s.lent;
        let off = switched_off(s.async_compute.old);
        let sites: Vec<(usize, &[u8])> = vec![
            (t.tags.rva, t.tags.old),
            (t.create.rva, &t.create.bytes),
            (t.created.rva, t.created.old),
            (t.queue.rva, &t.queue.bytes),
            (t.copy.rva, &t.copy.bytes),
            (s.async_compute.rva, &off),
            (s.async_kinds.rva, s.async_kinds.old),
            (t.kinds_added.rva, t.kinds_added.old),
        ];
        let pages: Vec<_> = sites
            .iter()
            .map(|&(rva, _)| rva & !0xFFF)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|p| p..p + 0x2000)
            .collect();
        let end = pages.last().unwrap().end;
        let base = title_image::with_pages(end, &pages);
        let held = || {
            sites
                .iter()
                .map(|&(rva, old)| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, old.len()) }.to_vec())
                .collect::<Vec<_>>()
        };
        let title = || sites.iter().for_each(|&(rva, old)| title_image::write(base + rva, old));
        for &(rva, old) in &sites {
            title();
            let mut other = old.to_vec();
            *other.last_mut().unwrap() ^= 0xFF;
            title_image::write(base + rva, &other);
            let before = held();
            assert!(place_all(s, base, 8, 0x40).is_err(), "title+{rva:#x}");
            assert_eq!(held(), before, "title+{rva:#x}");
        }
        title();
        place_all(s, base, 8, 0x40).unwrap();
        let now = held();
        assert_eq!(now[0], [&t.tags.old[..6], &[0x38]].concat());
        assert_eq!(now[2], GO_ON);
        assert_eq!(now[5], s.async_compute.old);
        assert_eq!(now[6], with_kinds_only(s.async_kinds.old, 0x40).unwrap());
        assert_eq!(now[7], [&t.kinds_added.old[..6], &[0x40]].concat());
        for k in [1, 3, 4] {
            assert!(now[k][0] == 0xE8 && now[k] != sites[k].1);
        }
        assert!(place_all(s, base, 8, 0x40).is_err());
        assert_eq!(held(), now);
    }

    fn lender(base: usize) -> Lender {
        Lender::of(table(), base, 8)
    }

    #[test]
    fn the_phases_are_known_by_the_code_they_start() {
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        let s = table();
        let phases = s.lent.phases;
        let known: std::collections::BTreeSet<usize> = phases.iter().map(|&(rva, _)| rva).collect();
        assert_eq!(known.len(), phases.len());
        for &(rva, _) in phases {
            assert_ne!(unsafe { ((base + rva) as *const u8).read() }, 0xE9, "title+{rva:#x} only jumps");
        }
        let of = |rva: usize| uses(phases, base, base + rva);
        for &(rva, _) in s.phases.weights {
            assert!(of(rva).is_some(), "title+{rva:#x}");
        }
        assert_eq!([LIGHTING, STRUCTURES, SHADOWS].map(of), [Some(0x820C), Some(0x40), Some(0)]);
        assert_eq!(of(0x43C_38A0), None);
    }

    #[repr(C)]
    struct Phase {
        wait: usize,
        function: usize,
        pad: [u32; 3],
        id: u32,
    }

    #[test]
    fn the_title_s_tasks_get_keys_without_a_hole_when_they_get_a_context() {
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        let (lender, pool) = (lender(base), Pool::new());
        pool.add(0x1000);
        let wave = [LIGHTING, SHADOWS, STRUCTURES, STRUCTURES].map(|rva| Phase {
            wait: 0,
            function: base + rva,
            pad: [7; 3],
            id: rva as u32 >> 4,
        });
        assert_eq!((std::mem::offset_of!(Phase, function), std::mem::offset_of!(Phase, id)), (lender.phase_function, lender.phase_id));
        let run = |kinds: u32| {
            unsafe { lender.frame_kinds().write(kinds) };
            pool.run_starts();
            let mut slots = vec![[0xAAAA_AAAAu32; SLOT / 4]; wave.len()];
            for (k, (slot, phase)) in slots.iter_mut().zip(&wave).enumerate() {
                let at = slot.as_mut_ptr() as usize;
                unsafe { lender.fill(&pool, at, &raw const *phase as usize, k as u32, k as u32, 40 + k as u32) };
                let word = |at: usize| slot[at / 4];
                assert_eq!(word(0) as usize | (word(4) as usize) << 32, &raw const *phase as usize);
                assert_eq!((word(8), word(0x10), word(0x14), word(0x20) & 0xFF, word(0x24)), (phase.id, 0, 0, 0, 40 + k as u32));
            }
            slots.iter().map(|slot| slot[KEY / 4]).collect::<Vec<_>>()
        };
        assert_eq!(run(0xDE4F), [0, WITHOUT, 1, 2]);
        assert_eq!(run(0x40), [WITHOUT, WITHOUT, 0, 1]);
        assert_eq!(run(0), [WITHOUT; 4]);
        assert_eq!(run(0x8), [0, WITHOUT, WITHOUT, WITHOUT]);
        let bare = Pool::new();
        lender.set_switch(true);
        unsafe { lender.frame_kinds().write(0xDE4F) };
        assert!(!unsafe { lender.lends(&bare, &raw const wave[0] as usize) });
        let now = unsafe { (((base + SWITCH) as *const u8).read(), lender.frame_kinds().read()) };
        assert_eq!(now, (0, 0), "no context was made: the title goes on without them");
    }

    struct Context(Vec<usize>);

    impl Context {
        fn new() -> Self {
            Self(vec![0x55; COMPANION / 8 + 1])
        }

        fn at(&self) -> usize {
            self.0.as_ptr() as usize
        }

        fn companion(&self) -> usize {
            unsafe { ((self.at() + COMPANION) as *const usize).read_volatile() }
        }
    }

    #[test]
    fn a_context_follows_the_graphics_context_it_is_lent_beside() {
        let pool = Pool::new();
        let (lent, graphics) = (Context::new(), [Context::new(), Context::new()]);
        pool.add(lent.at());
        pool.run_starts();
        for one in &graphics {
            tie_to_nothing(one);
        }
        for one in &graphics {
            let mut slot = [0u32; SLOT / 4];
            slot[KEY / 4] = pool.queue();
            let loan = unsafe { pool.lend(slot.as_ptr() as usize, one.at(), false) }.unwrap();
            assert_eq!((loan.context, one.companion(), lent.companion()), (lent.at(), lent.at(), one.at()));
            unsafe { pool.end(loan) };
            assert_eq!((one.companion(), lent.companion()), (0, 0));
        }
        let slot = [WITHOUT; SLOT / 4];
        assert!(unsafe { pool.lend(slot.as_ptr() as usize, graphics[0].at(), true) }.is_none());
        assert_eq!(graphics[0].companion(), 0);
    }

    fn tie_to_nothing(context: &Context) {
        unsafe { tie(context.at(), 0) };
    }

    #[test]
    fn one_context_is_kept_for_the_first_task_and_the_lighting_goes_before_others() {
        let pool = Pool::new();
        (1..=3).for_each(|context| pool.add(context));
        pool.run_starts();
        let keys: Vec<u32> = (0..6).map(|_| pool.queue()).collect();
        assert_eq!(keys, [0, 1, 2, 3, 4, 5]);
        let free = || keys.iter().map(|&key| pool.free_for(key)).collect::<Vec<_>>();
        let held = [4, 5].map(|key| pool.take(key, false).unwrap());
        assert_eq!(free(), [true, false, false, false, false, false], "the last one is the first task's");
        let first = pool.take(0, false).unwrap();
        assert_eq!(free(), [false; 6]);
        pool.give_back(4, held[0]);
        assert_eq!(free()[1..4], [true; 3], "the first task has its own");
        pool.give_back(0, first);
        assert_eq!(free()[1..4], [true; 3]);
        pool.lock().urgent = 1;
        assert_eq!(free()[1..4], [true, false, false], "a critical phase waits");
        assert!(pool.lock().may_take(3, true));
        pool.lock().urgent = 0;
        pool.give_back(5, held[1]);
        for key in 1..4 {
            let context = pool.take(key, false).unwrap();
            pool.give_back(key, context);
        }
        assert!(pool.lock().unfinished.is_empty());
        pool.run_starts();
        assert_eq!((pool.queue(), pool.lock().counts.left), (0, 0));
    }

    const TASKS: usize = 40;
    const WAVES: usize = 400;

    struct Dice(u64);

    impl Dice {
        fn below(&mut self, sides: usize) -> usize {
            self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
            (self.0 >> 33) as usize % sides
        }
    }

    #[derive(Clone, Copy)]
    enum Doing {
        Nothing,
        Asking { task: usize, key: u32, waited: bool, asleep: bool },
        Running { task: usize, loan: Option<(u32, usize)> },
        GivingBack { key: u32, context: usize },
        Ending { task: usize },
    }

    struct Wave<'a> {
        pool: &'a Pool,
        in_order: usize,
        waiting: Vec<(usize, u32)>,
        done: Vec<bool>,
        threads: Vec<Doing>,
        lent: Vec<usize>,
        most: usize,
        slept: [usize; 2],
        dice: Dice,
    }

    impl<'a> Wave<'a> {
        fn new(pool: &'a Pool, threads: usize, in_order: usize, turn: usize) -> Self {
            pool.run_starts();
            let key = |task: usize| if (task * 7 + turn) % 5 < 2 { pool.queue() } else { WITHOUT };
            Self {
                pool,
                in_order,
                waiting: (0..TASKS).map(|task| (task, key(task))).collect(),
                done: vec![false; TASKS],
                threads: vec![Doing::Nothing; threads],
                lent: Vec::new(),
                most: 0,
                slept: [0; 2],
                dice: Dice(turn as u64),
            }
        }

        fn may_go_on(&self, thread: usize) -> bool {
            match self.threads[thread] {
                Doing::Nothing => !self.waiting.is_empty(),
                Doing::Asking { asleep, .. } => !asleep,
                Doing::Running { task, .. } => self.done[..task].iter().all(|&done| done),
                Doing::GivingBack { .. } | Doing::Ending { .. } => true,
            }
        }

        fn pick(&mut self, thread: usize) -> (usize, u32) {
            let mut at = 0;
            if thread >= self.in_order {
                let picked = self.dice.below(self.waiting.len());
                let free = (picked..self.waiting.len()).find(|&k| self.pool.free_for(self.waiting[k].1));
                at = free.unwrap_or(picked);
            }
            self.waiting.remove(at)
        }

        fn ask(&mut self, task: usize, key: u32, waited: bool) -> Doing {
            let urgent = task % 7 == 0;
            if !self.pool.lock().may_take(key, urgent) {
                self.pool.lock().urgent += u32::from(urgent && !waited);
                self.slept[usize::from(urgent)] += 1;
                return Doing::Asking { task, key, waited: true, asleep: true };
            }
            let context = self.pool.take(key, urgent).unwrap();
            if urgent && waited {
                self.pool.lock().urgent -= 1;
                self.wake_all();
            }
            assert!(!self.lent.contains(&context), "lent twice at once");
            self.lent.push(context);
            self.most = self.most.max(self.lent.len());
            Doing::Running { task, loan: Some((key, context)) }
        }

        fn give_back(&mut self, key: u32, context: usize) {
            self.lent.retain(|&lent| lent != context);
            self.pool.give_back(key, context);
            self.wake_all();
        }

        fn wake_all(&mut self) {
            for thread in &mut self.threads {
                if let Doing::Asking { asleep, .. } = thread {
                    *asleep = false;
                }
            }
        }

        fn go_on(&mut self, thread: usize) {
            let doing = self.threads[thread];
            self.threads[thread] = match doing {
                Doing::Nothing => match self.pick(thread) {
                    (task, WITHOUT) => Doing::Running { task, loan: None },
                    (task, key) => Doing::Asking { task, key, waited: false, asleep: false },
                },
                Doing::Asking { task, key, waited, .. } => self.ask(task, key, waited),
                Doing::Running { task, loan: Some((key, context)) } if self.dice.below(2) == 0 => {
                    self.done[task] = true;
                    Doing::GivingBack { key, context }
                }
                Doing::Running { task, loan } => {
                    if let Some((key, context)) = loan {
                        self.give_back(key, context);
                    }
                    Doing::Ending { task }
                }
                Doing::GivingBack { key, context } => {
                    self.give_back(key, context);
                    Doing::Nothing
                }
                Doing::Ending { task } => {
                    self.done[task] = true;
                    Doing::Nothing
                }
            };
        }

        fn ends(&mut self) -> bool {
            loop {
                let able: Vec<usize> = (0..self.threads.len()).filter(|&thread| self.may_go_on(thread)).collect();
                if able.is_empty() {
                    return self.done.iter().all(|&done| done);
                }
                let next = able[self.dice.below(able.len())];
                self.go_on(next);
            }
        }
    }

    fn pool_beside(threads: usize) -> Pool {
        let pool = Pool::new();
        (0..room_beside(threads).0).for_each(|context| pool.add(context));
        pool
    }

    fn no_wave_stops(threads: usize, in_order: usize) -> [usize; 2] {
        let pool = pool_beside(threads);
        let (mut most, mut slept) = (0, [0; 2]);
        for turn in 0..WAVES {
            let mut wave = Wave::new(&pool, threads, in_order, turn);
            assert!(wave.ends(), "wave {turn}: {threads} threads, {in_order} in the title's order, wait for each other");
            most = most.max(wave.most);
            slept = [slept[0] + wave.slept[0], slept[1] + wave.slept[1]];
        }
        let state = pool.lock();
        let all = state.made;
        assert_eq!((most, state.free.len(), state.unfinished.len(), state.urgent), (all, all, 0, 0));
        assert_eq!((state.counts.left, state.counts.loans, state.counts.waits), (0, WAVES as u64 * 16, 0));
        slept
    }

    #[test]
    fn eight_threads_whose_tasks_wait_for_every_earlier_one_never_stop() {
        for in_order in [2, 1] {
            let [others, critical] = no_wave_stops(8, in_order);
            assert!(others != 0 && critical != 0, "no thread ever waited: the test proves nothing");
        }
    }

    #[test]
    fn nor_does_any_other_number_of_threads() {
        for threads in [6, 7, 9, 10] {
            no_wave_stops(threads, 2);
        }
    }

    #[test]
    fn they_do_stop_when_none_of_them_keeps_to_the_title_s_order() {
        let stops = (0..WAVES).filter(|&turn| !Wave::new(&pool_beside(8), 8, 0, turn).ends()).count();
        assert!(stops != 0, "the waves of these tests cannot show threads that wait for each other");
    }

    fn until<T>(what: &str, mut seen: impl FnMut() -> Option<T>) -> T {
        for _ in 0..6_000 {
            if let Some(seen) = seen() {
                return seen;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{what}");
    }

    #[test]
    fn a_thread_that_waits_is_told_when_it_may_take_a_context() {
        static SHARED: Pool = Pool::new();
        (0..2).for_each(|context| SHARED.add(context));
        SHARED.run_starts();
        let keys = [(); 5].map(|()| SHARED.queue());
        let held = [keys[0], keys[1]].map(|key| SHARED.take(key, false).unwrap());
        let (tell, told) = std::sync::mpsc::channel();
        let asks = |key: u32, urgent: bool| {
            let (tell, waits) = (tell.clone(), SHARED.lock().counts.waits);
            std::thread::spawn(move || tell.send((key, SHARED.take(key, urgent).unwrap())));
            until("a thread does not wait though no context is free", || (SHARED.lock().counts.waits != waits).then_some(()));
        };
        let takes = || until("a thread goes on waiting though a context is free for it", || told.try_recv().ok());

        asks(keys[2], false);
        SHARED.give_back(keys[1], held[1]);
        assert_eq!(takes(), (keys[2], held[1]));

        asks(keys[3], true);
        asks(keys[4], false);
        let mut state = SHARED.lock();
        state.free.extend(held);
        state.unfinished.drain(..2);
        drop(state);
        until("the critical phase goes on waiting though a context is free for it", || {
            let waits = SHARED.lock().urgent != 0;
            if waits {
                SHARED.changed.notify_one();
            }
            (!waits).then_some(())
        });
        let mut both = [takes(), takes()].map(|(key, _)| key);
        both.sort_unstable();
        assert_eq!(both, [keys[3], keys[4]]);
    }
}
