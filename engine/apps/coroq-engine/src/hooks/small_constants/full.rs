// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::{MAP, TAKE, UNIT};
use crate::hooks::title_has;

const WORDS: usize = MAP + 8;
const UNITS: usize = MAP + 12;
const UNITS_OF_A_WORD: usize = 32;

const FOR_CONSTANTS: usize = 256 << 10;
const FOR_TABLES: usize = 64 << 10;
const SET_ASIDE: usize = FOR_CONSTANTS + FOR_TABLES;
const CROWDED: u32 = 75;

const MAKES_THE_HEAP: usize = 0x5AC_F0E0;
const ASKS_FOR_THE_HEAP: (usize, [u8; 5]) = (0xCC_8863, [0xE8, 0x78, 0x68, 0xE0, 0x04]);
const ASK_FOR_CONSTANTS: [(usize, [u8; 5]); 2] =
    [(0x4F9_6713, [0xE8, 0xE8, 0x37, 0x16, 0xFB]), (0x4F9_69D3, [0xE8, 0x28, 0x35, 0x16, 0xFB])];
const ASK_FOR_A_TABLE: [(usize, [u8; 5]); 3] = [
    (0x4F9_676B, [0xE8, 0x90, 0x37, 0x16, 0xFB]),
    (0x249_A8F7, [0xE8, 0x04, 0xF6, 0xC5, 0xFD]),
    (0x4F6_6A65, [0xE8, 0x96, 0x34, 0x19, 0xFB]),
];
const FINDS_NO_ROOM: usize = 0xF_A018;
const GIVES_THE_UNIT_BEFORE: [u8; 9] = [0x41, 0xB8, 0xFF, 0xFF, 0xFF, 0xFF, 0x45, 0x89, 0xFE];
const GIVES_THE_UNIT_BEHIND: [u8; 9] = [0x45, 0x89, 0xC8, 0x41, 0x89, 0xC6, 0x0F, 0x1F, 0x00];

pub(super) type Take = extern "system" fn(*mut [usize; 2], usize) -> usize;
pub(super) type Make = extern "system" fn(usize, usize);

pub(super) struct Hooks {
    pub(super) constants: Take,
    pub(super) table: Take,
    pub(super) heap: Make,
}

struct Ring {
    first: AtomicUsize,
    next: AtomicUsize,
    units: usize,
}

impl Ring {
    fn of(bytes: usize) -> Self {
        Ring { first: AtomicUsize::new(0), next: AtomicUsize::new(0), units: bytes / UNIT }
    }

    fn next(&self, units: usize) -> usize {
        let place = |next: usize| if next + units <= self.units { next } else { 0 };
        let moved = self.next.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| Some(place(next) + units));
        let (Ok(next) | Err(next)) = moved;
        self.first.load(Ordering::Acquire) + UNIT * place(next)
    }
}

pub(super) struct Spare {
    base: usize,
    constants: Ring,
    tables: Ring,
    least_refused: AtomicUsize,
    refused: AtomicU64,
    crowded: AtomicBool,
    one_at_a_time: Mutex<()>,
}

static SPARE: OnceLock<Spare> = OnceLock::new();

impl Spare {
    pub(super) fn of(base: usize) -> Self {
        Spare {
            base,
            constants: Ring::of(FOR_CONSTANTS),
            tables: Ring::of(FOR_TABLES),
            least_refused: AtomicUsize::new(usize::MAX),
            refused: AtomicU64::new(0),
            crowded: AtomicBool::new(false),
            one_at_a_time: Mutex::new(()),
        }
    }

    pub(super) fn made(&self, first: usize, bytes: usize) {
        let make: Make = unsafe { std::mem::transmute(self.base + MAKES_THE_HEAP) };
        make(first, bytes);
        let words = bytes.saturating_sub(SET_ASIDE) / (UNIT * UNITS_OF_A_WORD);
        let units = words * UNITS_OF_A_WORD;
        if UNIT * units < SET_ASIDE {
            let put_back =
                unsafe { coroq_loader::patch(self.base + FINDS_NO_ROOM, &GIVES_THE_UNIT_BEHIND, &GIVES_THE_UNIT_BEFORE) };
            tracing::warn!(bytes, ?put_back, "small constants: the title's heap is too small to set a part of it aside");
            return;
        }
        for (rva, value) in [(WORDS, words), (UNITS, units)] {
            unsafe { ((self.base + rva) as *mut u32).write_volatile(value as u32) };
        }
        let behind = first + UNIT * units;
        self.tables.first.store(behind + FOR_CONSTANTS, Ordering::Release);
        self.constants.first.store(behind, Ordering::Release);
        tracing::info!(
            "small constants: the title's heap has {} KB, and {} KB behind them for the blocks that find no room there, which \
             the title would write outside it (COROQ_SMALL_CONSTANTS_FULL=0: as the title)",
            UNIT * units >> 10,
            SET_ASIDE >> 10
        );
    }

    pub(super) fn constants(&self, out: *mut [usize; 2], bytes: usize) -> usize {
        self.take(&self.constants, out, bytes)
    }

    pub(super) fn table(&self, out: *mut [usize; 2], bytes: usize) -> usize {
        self.take(&self.tables, out, bytes)
    }

    fn take(&self, ring: &Ring, out: *mut [usize; 2], bytes: usize) -> usize {
        let units = bytes.div_ceil(UNIT);
        if units < self.least_refused.load(Ordering::Relaxed) {
            let take: Take = unsafe { std::mem::transmute(self.base + TAKE) };
            let turn =
                self.crowded.load(Ordering::Relaxed).then(|| self.one_at_a_time.lock().unwrap_or_else(PoisonError::into_inner));
            let at = take(out, bytes);
            drop(turn);
            if at != self.constants.first.load(Ordering::Acquire) {
                return at;
            }
            self.crowded.store(true, Ordering::Relaxed);
            self.least_refused.fetch_min(units, Ordering::Relaxed);
        }
        self.refused.fetch_add(1, Ordering::Relaxed);
        let at = ring.next(units);
        unsafe { out.write([at, 0]) };
        at
    }

    pub(super) fn look(&self) -> u64 {
        self.least_refused.store(usize::MAX, Ordering::Relaxed);
        self.refused.load(Ordering::Relaxed)
    }

    pub(super) fn filled(&self, percent: u32) {
        self.crowded.store(percent >= CROWDED, Ordering::Relaxed);
    }
}

extern "system" fn constants_asked(out: *mut [usize; 2], bytes: usize) -> usize {
    SPARE.get().map_or(0, |spare| spare.constants(out, bytes))
}

extern "system" fn table_asked(out: *mut [usize; 2], bytes: usize) -> usize {
    SPARE.get().map_or(0, |spare| spare.table(out, bytes))
}

extern "system" fn heap_asked(first: usize, bytes: usize) {
    if let Some(spare) = SPARE.get() {
        spare.made(first, bytes);
    }
}

pub(super) unsafe fn place(base: usize, hooks: &Hooks) -> Result<(), String> {
    let of_a_table = ASK_FOR_A_TABLE.iter().map(|call| (call, hooks.table as usize));
    let of_constants = ASK_FOR_CONSTANTS.iter().map(|call| (call, hooks.constants as usize));
    let calls: Vec<_> = of_a_table.chain(of_constants).chain([(&ASKS_FOR_THE_HEAP, hooks.heap as usize)]).collect();
    let mut known: Vec<(usize, &[u8])> = vec![(FINDS_NO_ROOM, &GIVES_THE_UNIT_BEFORE)];
    known.extend(calls.iter().map(|((rva, bytes), _)| (*rva, &bytes[..])));
    unsafe {
        title_has(base, &known)?;
        for ((rva, bytes), hook) in calls {
            coroq_loader::call_site(base + rva, bytes, hook).map_err(|e| e.to_string())?;
        }
        coroq_loader::patch(base + FINDS_NO_ROOM, &GIVES_THE_UNIT_BEFORE, &GIVES_THE_UNIT_BEHIND).map_err(|e| e.to_string())
    }
}

pub(super) fn refused() -> u64 {
    SPARE.get().map_or(0, Spare::look)
}

pub(super) fn filled(percent: u32) {
    if let Some(spare) = SPARE.get() {
        spare.filled(percent);
    }
}

pub(super) fn install(base: usize) -> bool {
    let hooks = Hooks { constants: constants_asked, table: table_asked, heap: heap_asked };
    let placed = match SPARE.set(Spare::of(base)) {
        Ok(()) => unsafe { place(base, &hooks) },
        Err(_) => Err("placed already".to_owned()),
    };
    if let Err(why) = &placed {
        tracing::warn!("small constants: a block that finds no room in the title's heap is written outside it: {why}");
    }
    placed.is_ok()
}

#[cfg(test)]
mod tests;
