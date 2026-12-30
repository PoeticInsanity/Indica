// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicU64, AtomicUsize,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::thread_policy::{HybridTopology, hybrid_topology};

#[cfg(test)]
mod tests;
mod who;

#[cfg(test)]
use tests::title_tls_block;

use super::title_has;
#[cfg(not(test))]
use super::title_tls_block;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_SPARE_THREADS";

const EIGHT: u32 = 0;
const FIVE: u32 = 1;
const MOST_LENT: usize = 4;
const USUALLY_LENT: usize = 3;
const LENDS_FROM_FAST_CORES: usize = 16;

const BODY: usize = 0x21B_6CA0;
const LINK: usize = 0x221_C4C0;
const TAKE: usize = 0x4D9_D9F0;
const WAKE: usize = 0x4DA_4240;
const GROUPS: usize = 0x71B_FD00;
const GROUP: usize = 0x40;

const BODY_CALL: (usize, [u8; 5]) = (0x81_2696, [0xE8, 0x05, 0x46, 0x9A, 0x01]);
const TITLE_LINKS: (usize, [u8; 5]) = (0x21B_6CF7, [0xE8, 0xC4, 0x57, 0x06, 0x00]);
const TAKES_ITS_OWN: [(usize, [u8; 5]); 2] =
    [(0x221_C25C, [0xE8, 0x8F, 0x17, 0xB8, 0x02]), (0x221_C3A0, [0xE8, 0x4B, 0x16, 0xB8, 0x02])];
const TAKES_ELSEWHERE: (usize, [u8; 5]) = (0x221_C38A, [0xE8, 0x61, 0x16, 0xB8, 0x02]);
const WAKES_ELSEWHERE: (usize, [u8; 5]) = (0x4DA_4237, [0xE9, 0x04, 0x00, 0x00, 0x00]);

const GROUP_OF_THE_THREAD: usize = 0x534;

type Body = unsafe extern "win64" fn();
type Link = unsafe extern "win64" fn(u32, u32);
type Take = unsafe extern "win64" fn(usize) -> usize;
type Wake = unsafe extern "win64" fn(usize, u32);

static BASE: AtomicUsize = AtomicUsize::new(0);
static TURNS: Turns = Turns::of(SWITCH);
static MOST: AtomicUsize = AtomicUsize::new(0);
static OPEN: AtomicBool = AtomicBool::new(false);
static LENT: AtomicUsize = AtomicUsize::new(0);
static TASKS: AtomicU64 = AtomicU64::new(0);
static WHO_ASKED: AtomicU32 = AtomicU32::new(0);
static MOST_LISTS: AtomicU32 = AtomicU32::new(0);
static LISTS_LOST: AtomicU32 = AtomicU32::new(0);

struct Guest {
    lent: Cell<bool>,
    word: Cell<u32>,
    lists: RefCell<Vec<who::List>>,
}

thread_local! {
    static GUEST: Guest =
        const { Guest { lent: Cell::new(false), word: Cell::new(who::NO_WORD), lists: RefCell::new(Vec::new()) } };
}

fn title<F: Copy>(rva: usize) -> F {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    let at = BASE.load(Acquire) + rva;
    unsafe { std::mem::transmute_copy(&at) }
}

unsafe fn group_of_the_thread(group: u32) {
    unsafe { ((title_tls_block() + GROUP_OF_THE_THREAD) as *mut u32).write(group) };
}

fn is_the(group: u32, at: usize) -> bool {
    at == BASE.load(Acquire) + GROUPS + GROUP * group as usize
}

pub(super) fn one_more_may_help() -> bool {
    !OPEN.load(Acquire) || LENT.load(Acquire) < MOST.load(Relaxed)
}

unsafe extern "win64" fn image_goes_by() {
    unsafe { title::<Body>(BODY)() };
    unsafe { help_all_along(TURNS.on()) };
}

unsafe fn help_all_along(on: bool) {
    OPEN.store(on, Release);
    if on {
        unsafe { title::<Link>(LINK)(FIVE, EIGHT) };
    }
}

unsafe extern "win64" fn title_links(helped: u32, helper: u32) {
    OPEN.store(false, Release);
    unsafe { title::<Link>(LINK)(helped, helper) };
}

unsafe fn lend() {
    GUEST.with(|guest| {
        guest.word.set(who::NO_WORD);
        guest.lent.set(true);
    });
    unsafe { group_of_the_thread(EIGHT) };
}

unsafe fn give_back() {
    GUEST.with(|guest| {
        if guest.lent.replace(false) {
            guest.lists.borrow_mut().clear();
            unsafe { group_of_the_thread(FIVE) };
            LENT.fetch_sub(1, AcqRel);
        }
    });
}

unsafe extern "win64" fn takes_its_own(group: usize) -> usize {
    unsafe {
        give_back();
        title::<Take>(TAKE)(group)
    }
}

unsafe extern "win64" fn takes_elsewhere(group: usize) -> usize {
    let take: Take = title(TAKE);
    if !OPEN.load(Acquire) || !is_the(EIGHT, group) {
        return unsafe { take(group) };
    }
    let most = MOST.load(Relaxed);
    if LENT.fetch_update(AcqRel, Relaxed, |lent| (lent < most).then_some(lent + 1)).is_err() {
        return 0;
    }
    let task = unsafe { take(group) };
    if task == 0 {
        LENT.fetch_sub(1, AcqRel);
        return 0;
    }
    unsafe { lend() };
    tell(TASKS.fetch_add(1, Relaxed) + 1);
    task
}

unsafe extern "win64" fn wakes_elsewhere(group: usize, threads: u32) {
    let ours = OPEN.load(Acquire) && is_the(FIVE, group);
    let threads = if ours { threads.min(MOST.load(Relaxed) as u32) } else { threads };
    unsafe { title::<Wake>(WAKE)(group, threads) }
}

fn tell(tasks: u64) {
    if tasks.is_power_of_two() && tasks.trailing_zeros() % 3 == 1 {
        tracing::info!(
            "update: {tasks} tasks of the eight threads taken by the five others while they had none; who runs them \
             was asked {} times; at most {} lists at once for one object, {} lost ({SWITCH})",
            WHO_ASKED.load(Relaxed),
            MOST_LISTS.load(Relaxed),
            LISTS_LOST.load(Relaxed)
        );
    }
}

unsafe fn place(base: usize, most: usize) -> Result<(), String> {
    let calls = [BODY_CALL, TITLE_LINKS, TAKES_ITS_OWN[0], TAKES_ITS_OWN[1], TAKES_ELSEWHERE, WAKES_ELSEWHERE];
    unsafe {
        title_has(base, &calls.each_ref().map(|(rva, bytes)| (*rva, &bytes[..])))?;
        BASE.store(base, Release);
        MOST.store(most, Relaxed);
        who::place(base)?;
        let site = |(rva, bytes): (usize, [u8; 5]), ours: usize| {
            super::fence_wait::title_code_patched(rva, bytes.len());
            coroq_loader::call_site(base + rva, &bytes, ours).map_err(|e| e.to_string())
        };
        site(TITLE_LINKS, title_links as *const () as usize)?;
        for call in TAKES_ITS_OWN {
            site(call, takes_its_own as *const () as usize)?;
        }
        site(TAKES_ELSEWHERE, takes_elsewhere as *const () as usize)?;
        let (rva, bytes) = WAKES_ELSEWHERE;
        coroq_loader::jmp_site(base + rva, &bytes, wakes_elsewhere as *const () as usize).map_err(|e| e.to_string())?;
        site(BODY_CALL, image_goes_by as *const () as usize)
    }
}

fn fast_cores(pc: Option<&HybridTopology>) -> Option<usize> {
    pc.map(|pc| pc.p_phys_cores)
}

fn said(asked: Option<&str>) -> Option<&str> {
    asked.map(str::trim).filter(|asked| !asked.is_empty())
}

fn lent(asked: Option<&str>, fast: Option<usize>) -> Option<usize> {
    match said(asked).map(str::to_ascii_lowercase).as_deref() {
        None => fast.filter(|fast| *fast >= LENDS_FROM_FAST_CORES).map(|_| USUALLY_LENT),
        Some("1" | "on" | "true" | "yes") => Some(USUALLY_LENT),
        Some(number) => number.parse().ok().filter(|most| (2..=MOST_LENT).contains(most)),
    }
}

fn why(asked: Option<&str>, fast: Option<usize>) -> String {
    if let Some(asked) = said(asked) {
        return format!("{SWITCH}={asked}");
    }
    let counted = fast.map_or_else(|| "unknown number of".to_owned(), |fast| fast.to_string());
    match lent(None, fast) {
        Some(_) => format!("{counted} fast cores: on by itself, {SWITCH}=0 to turn it off"),
        None => format!("{counted} fast cores: off, {SWITCH}=1 to try"),
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "its five other threads help its eight at the end of the update only, as the title has it";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("update: {AS_BEFORE} (another build of the title)");
        return;
    }
    let (asked, fast) = (std::env::var(SWITCH).ok(), fast_cores(hybrid_topology()));
    let why = why(asked.as_deref(), fast);
    let Some(most) = lent(asked.as_deref(), fast) else {
        tracing::info!("update: {AS_BEFORE} ({why})");
        return;
    };
    match unsafe { place(base, most) } {
        Ok(()) => tracing::info!("update: up to {most} of its five other threads help its eight all along ({why})"),
        Err(e) => tracing::warn!("update: the threads that are free help no more than before: {e}; {AS_BEFORE}"),
    }
}
