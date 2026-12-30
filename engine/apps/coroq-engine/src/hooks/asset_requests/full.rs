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
pub(super) type Record = extern "system" fn(usize, *mut u32);

const NONE_LEFT: u32 = 0x1_FFFE;

pub(super) struct Refusals {
    nodes: usize,
    records: usize,
    room_at: usize,
    in_use_at: usize,
    pub(super) record: usize,
    pub(super) original: AtomicUsize,
    on_the_way: AtomicU32,
    pub(super) refused: AtomicU64,
    pub(super) unrecorded: AtomicU64,
}

static REFUSALS: OnceLock<Refusals> = OnceLock::new();

fn worth_saying(count: &AtomicU64) -> Option<u64> {
    let count = count.fetch_add(1, Ordering::Relaxed) + 1;
    count.is_power_of_two().then_some(count)
}

impl Refusals {
    pub(super) fn of(base: usize, table: &AssetRequests) -> Refusals {
        let [.., nodes] = &table.pools;
        Refusals {
            nodes: base + nodes.global,
            records: base + table.records.reserve,
            room_at: table.room_at,
            in_use_at: table.in_use_at,
            record: base + table.records.makes,
            original: AtomicUsize::new(0),
            on_the_way: AtomicU32::new(0),
            refused: AtomicU64::new(0),
            unrecorded: AtomicU64::new(0),
        }
    }

    fn room_and_use(&self, reserve: usize) -> [u32; 2] {
        let made = unsafe { (reserve as *const usize).read_volatile() };
        let number = |at: usize| unsafe { ((made + at) as *const u32).read_volatile() };
        if made == 0 { [0; 2] } else { [self.room_at, self.in_use_at].map(number) }
    }

    fn left(&self) -> u32 {
        let [room, in_use] = self.room_and_use(self.nodes);
        room.saturating_sub(in_use)
    }

    pub(super) fn request(&self, keys: *const Keys, first: u32, second: u32, third: u8) -> usize {
        let original: Request = unsafe { std::mem::transmute(self.original.load(Ordering::Acquire)) };
        let nodes = unsafe { (*keys).count };
        let on_the_way = self.on_the_way.fetch_add(nodes, Ordering::AcqRel) + nodes;
        let made = if on_the_way <= self.left() { original(keys, first, second, third) } else { 0 };
        self.on_the_way.fetch_sub(nodes, Ordering::AcqRel);
        if made == 0
            && nodes != 0
            && let Some(refused) = worth_saying(&self.refused)
        {
            tracing::warn!(
                refused,
                "asset requests: a request is refused, for the title's reserve of requests or of their nodes is full; \
                 what it asks for is missing until it is asked again (COROQ_ASSET_POOL_FULL=0: the title stops; said \
                 at 1, 2, 4, 8, ...)"
            );
        }
        made
    }

    pub(super) fn record(&self, of: usize, made: *mut u32) {
        let record: Record = unsafe { std::mem::transmute(self.record) };
        record(of, made);
        let [number, _, place] = unsafe { made.cast::<[u32; 3]>().read() };
        if (number, place) == (0, NONE_LEFT)
            && let Some(unrecorded) = worth_saying(&self.unrecorded)
        {
            let [room, in_use] = self.room_and_use(self.records);
            tracing::warn!(
                unrecorded,
                in_use,
                room,
                "asset requests: an object of the world goes without the record the title keeps of it, for the reserve of \
                 these records is full (COROQ_ASSET_POOL_FULL=0: the title stops; said at 1, 2, 4, 8, ...)"
            );
        }
    }
}

extern "system" fn request(keys: *const Keys, first: u32, second: u32, third: u8) -> usize {
    REFUSALS.get().map_or(0, |refusals| refusals.request(keys, first, second, third))
}

extern "system" fn record(of: usize, made: *mut u32) {
    if let Some(refusals) = REFUSALS.get() {
        refusals.record(of, made);
    }
}

pub(super) unsafe fn place(
    base: usize,
    table: &AssetRequests,
    request: Request,
    record: Record,
    original: &AtomicUsize,
) -> Result<(), String> {
    let [assets, requests] = table.full;
    let traps = [assets, requests, table.records.full].map(|trap| (base + trap.rva, trap.old, trap.new));
    unsafe { coroq_loader::patch_all(&traps) }.map_err(|e| e.to_string())?;
    let (at, call) = (&table.request, &table.records.make);
    unsafe { coroq_loader::detour(base + at.rva, at.entry, at.rip_relative, request as *const () as usize, original) }
        .map_err(|e| format!("the nodes of the requests: {e}"))?;
    if let Err(e) = unsafe { coroq_loader::call_site(base + call.rva, &call.bytes, record as *const () as usize) } {
        tracing::warn!("asset requests: an object that gets no record is not said: {e}");
    }
    Ok(())
}

pub(super) fn install(base: usize, table: &AssetRequests) -> bool {
    let refusals = REFUSALS.get_or_init(|| Refusals::of(base, table));
    let placed = unsafe { place(base, table, request, record, &refusals.original) };
    if let Err(why) = &placed {
        tracing::warn!("asset requests: the title stops when one of these reserves is full: {why}");
    }
    placed.is_ok()
}
