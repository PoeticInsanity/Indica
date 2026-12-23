// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::ID3D12Heap;

use super::{Kind, ahead, let_go, pools};
use crate::host::gpu_upload;
use crate::memory::card_budget;
use crate::memory::commit::{Judge, Room, SMALL_PC_MB, judge, low_ram, room};

const LOOKS: u32 = 5;
const REST_MS: u64 = 60_000;

#[derive(Clone, Copy, Debug)]
struct Look {
    used: u64,
    target: u64,
    lowered: bool,
    uploads: u64,
    free: u64,
    keeps: u64,
    short: bool,
}

impl Look {
    fn of([used, target]: [u64; 2], lowered: bool, uploads: u64, room: &Room, low: bool, judge: Judge) -> Look {
        Look {
            used,
            target,
            lowered,
            uploads,
            free: room.available_mb.saturating_mul(1 << 20),
            keeps: low_ram::ram_lines(judge).0,
            short: low || room.pressed_by(judge),
        }
    }

    fn card_full(&self) -> bool {
        !self.lowered && self.used >= self.target
    }

    fn pc_has_room(&self) -> bool {
        !self.short && self.free >= self.uploads.saturating_add(self.keeps)
    }

    fn comes_back(&self) -> bool {
        self.short && self.used.saturating_add(self.uploads) < self.target
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Stays,
    Waits,
    Turns(bool),
}

struct Watch {
    looks: u32,
    turned_ms: Option<u64>,
    turns: u64,
    waited: bool,
}

impl Watch {
    const fn new() -> Self {
        Watch { looks: 0, turned_ms: None, turns: 0, waited: false }
    }

    fn second(&mut self, now: u64, left: bool, look: &Look) -> Step {
        let wants = if left { look.comes_back() } else { look.card_full() };
        self.looks = if wants { self.looks.saturating_add(1) } else { 0 };
        if self.looks < LOOKS || self.turned_ms.is_some_and(|at| now.saturating_sub(at) < REST_MS) {
            return Step::Stays;
        }
        if !left && !look.pc_has_room() {
            return Step::Waits;
        }
        self.looks = 0;
        self.turned_ms = Some(now);
        self.turns += 1;
        Step::Turns(!left)
    }
}

static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

fn watch() -> MutexGuard<'static, Watch> {
    WATCH.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn side(kind: Kind, heap: &ID3D12Heap) -> bool {
    kind == Kind::Upload && gpu_upload::made_off_the_card(&unsafe { heap.GetDesc() }.Properties)
}

struct Turned {
    made: usize,
    ms: f64,
    at_once: u64,
}

fn turn(left: bool) -> Turned {
    let started = std::time::Instant::now();
    gpu_upload::turn(left);
    let ready = ahead::uploads_ready();
    let (made, ms) = (ready.len(), started.elapsed().as_secs_f64() * 1e3);
    let gone = {
        let mut pools = pools();
        let pool = &mut pools[Kind::Upload as usize];
        let gone = pool.turn(left);
        for (key, heap, size) in ready {
            let number = pool.install_empty(key, heap, size, crate::host::now_ms());
            pool.belongs(number, left);
        }
        gone
    };
    let at_once = gone.iter().map(|h| h.size).sum();
    for h in gone {
        let_go(Kind::Upload as usize, h);
    }
    Turned { made, ms, at_once }
}

fn small_pc(total_mb: u64) -> bool {
    (1..=SMALL_PC_MB).contains(&total_mb)
}

pub(super) fn small_heaps(left: bool) -> bool {
    static SMALL: OnceLock<bool> = OnceLock::new();
    left && *SMALL.get_or_init(|| small_pc(room().total_mb))
}

fn look() -> Option<Look> {
    let f = card_budget::pressure_figures(card_budget::figures())?;
    let (_, held, _, free) = pools()[Kind::Upload as usize].held();
    let uploads = (held - free).saturating_add(ahead::uploads_stock(!gpu_upload::has_left()));
    Some(Look::of([f.used, f.target()], card_budget::held_for_windows(), uploads, &room(), low_ram::low_ram(), judge()))
}

pub(super) fn second() {
    if !gpu_upload::may_leave() {
        return;
    }
    let Some(look) = look() else { return };
    let (step, first_wait) = {
        let mut watch = watch();
        let step = watch.second(crate::host::now_ms(), gpu_upload::has_left(), &look);
        (step, step == Step::Waits && !std::mem::replace(&mut watch.waited, true))
    };
    if first_wait {
        tracing::info!(
            "upload memory: the card is full ({} MB in use, target {} MB), but the PC has {} MB of RAM free and {} MB are \
             asked for ({} for it, {} kept free): it stays on the card until there is room (said once)",
            look.used >> 20,
            look.target >> 20,
            look.free >> 20,
            look.uploads.saturating_add(look.keeps) >> 20,
            look.uploads >> 20,
            look.keeps >> 20,
        );
    }
    let Step::Turns(left) = step else { return };
    let done = turn(left);
    let (heaps, bytes, used) = pools()[Kind::Upload as usize].behind();
    tracing::info!(
        "upload memory: {} ({} MB in use, target {} MB, {LOOKS} s in a row; RAM {} MB free): the heaps made from now on {}; \
         {} made for it in {:.1} ms, {} MB of empty ones let go at once, {heaps} more ({} MB, {} MB in use) go as they empty",
        if left { "the card is full" } else { "the PC is short of memory and the card has room" },
        look.used >> 20,
        look.target >> 20,
        look.free >> 20,
        if left { "stay in the PC" } else { "go where the driver puts them, on the card" },
        done.made,
        done.ms,
        done.at_once >> 20,
        bytes >> 20,
        used >> 20,
    );
}

pub(super) fn line() {
    if !gpu_upload::may_leave() {
        return;
    }
    let ((heaps, bytes, ..), (behind, behind_bytes, behind_used)) = {
        let pools = pools();
        let pool = &pools[Kind::Upload as usize];
        (pool.held(), pool.behind())
    };
    let turns = watch().turns;
    tracing::info!(
        "upload memory and the full card: new heaps {} now, {turns} turns since the start; {heaps} heaps there ({} MB), \
         {behind} left on the other side ({} MB, {} MB in use)",
        if gpu_upload::has_left() { "in the PC" } else { "on the card" },
        bytes >> 20,
        behind_bytes >> 20,
        behind_used >> 20,
    );
}

#[cfg(test)]
mod tests;
