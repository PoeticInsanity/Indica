// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use coroq_game::hooks::AssetRequests;

#[repr(C)]
pub(super) struct Keys {
    pub(super) first: *const u64,
    pub(super) count: u32,
}

pub(super) type Request = extern "system" fn(*const Keys, u32, u32, u8) -> usize;

pub(super) struct Refusals {
    nodes: usize,
    room_at: usize,
    in_use_at: usize,
    pub(super) original: AtomicUsize,
    on_the_way: AtomicU32,
    pub(super) refused: AtomicU64,
}

static REFUSALS: OnceLock<Refusals> = OnceLock::new();

impl Refusals {
    pub(super) fn of(base: usize, table: &AssetRequests) -> Refusals {
        let [.., nodes] = &table.pools;
        Refusals {
            nodes: base + nodes.global,
            room_at: table.room_at,
            in_use_at: table.in_use_at,
            original: AtomicUsize::new(0),
            on_the_way: AtomicU32::new(0),
            refused: AtomicU64::new(0),
        }
    }

    fn left(&self) -> u32 {
        let made = unsafe { (self.nodes as *const usize).read_volatile() };
        let number = |at: usize| unsafe { ((made + at) as *const u32).read_volatile() };
        if made == 0 { 0 } else { number(self.room_at).saturating_sub(number(self.in_use_at)) }
    }

    pub(super) fn request(&self, keys: *const Keys, first: u32, second: u32, third: u8) -> usize {
        let original: Request = unsafe { std::mem::transmute(self.original.load(Ordering::Acquire)) };
        let nodes = unsafe { (*keys).count };
        let on_the_way = self.on_the_way.fetch_add(nodes, Ordering::AcqRel) + nodes;
        let made = if on_the_way <= self.left() { original(keys, first, second, third) } else { 0 };
        self.on_the_way.fetch_sub(nodes, Ordering::AcqRel);
        if made == 0 && nodes != 0 {
            self.say();
        }
        made
    }

    fn say(&self) {
        let refused = self.refused.fetch_add(1, Ordering::Relaxed) + 1;
        if refused.is_power_of_two() {
            tracing::warn!(
                refused,
                "asset requests: a request is refused, for the title's reserve of requests or of their nodes is full; \
                 what it asks for is missing until it is asked again (COROQ_ASSET_POOL_FULL=0: the title stops; said \
                 at 1, 2, 4, 8, ...)"
            );
        }
    }
}

extern "system" fn request(keys: *const Keys, first: u32, second: u32, third: u8) -> usize {
    REFUSALS.get().map_or(0, |refusals| refusals.request(keys, first, second, third))
}

pub(super) unsafe fn place(base: usize, table: &AssetRequests, hook: Request, original: &AtomicUsize) -> Result<(), String> {
    let traps = table.full.map(|trap| (base + trap.rva, trap.old, trap.new));
    unsafe { coroq_loader::patch_all(&traps) }.map_err(|e| e.to_string())?;
    let at = &table.request;
    unsafe { coroq_loader::detour(base + at.rva, at.entry, at.rip_relative, hook as *const () as usize, original) }
        .map_err(|e| format!("the nodes of the requests: {e}"))
}

pub(super) fn install(base: usize, table: &AssetRequests) -> bool {
    let refusals = REFUSALS.get_or_init(|| Refusals::of(base, table));
    let placed = unsafe { place(base, table, request, &refusals.original) };
    if let Err(why) = &placed {
        tracing::warn!("asset requests: the title stops when one of these reserves is full: {why}");
    }
    placed.is_ok()
}
