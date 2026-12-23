// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicBool;

use windows::Win32::Graphics::Direct3D12::ID3D12Heap;

use super::*;
use crate::host::gpu_upload::shares_memory;
use crate::memory::hybrid::direct_reads::{placed, private_committed};

#[cfg(test)]
mod tests;

pub(super) const GRAIN: u64 = 64 << 10;
const NAMED: u32 = ((LARGE - TAIL) / GRAIN) as u32;
const LEAST: u64 = GRAIN;
const READ_PAST: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Read {
    Copied,
    ForWantOfRoom,
    InPlace,
}

const ON_SHARED_CHIPS: Read = Read::Copied;
const ON_CARDS: Read = Read::Copied;

fn asked(value: Option<&str>, shared: bool) -> Read {
    match value.map(str::trim) {
        Some("all") => Read::InPlace,
        Some("1") if shared => Read::InPlace,
        Some("1") => Read::ForWantOfRoom,
        Some("0") => Read::Copied,
        _ if shared => ON_SHARED_CHIPS,
        _ => ON_CARDS,
    }
}

fn chosen() -> Read {
    static CHOSEN: std::sync::OnceLock<Read> = std::sync::OnceLock::new();
    if let Some(&chosen) = CHOSEN.get() {
        return chosen;
    }
    if crate::host::host().is_none() {
        return Read::Copied;
    }
    *CHOSEN.get_or_init(|| {
        let shared = shares_memory();
        let chosen = asked(std::env::var("COROQ_GEOMETRY_IN_PLACE").ok().as_deref(), shared);
        tracing::info!(
            shared,
            least_kb = LEAST >> 10,
            "pieces: streamed geometry is {} (COROQ_GEOMETRY_IN_PLACE: 0 copied; 1 read where the title keeps it, on a card \
             with memory of its own only what would go to the PC's; all, everything on every card)",
            match chosen {
                Read::Copied => "copied for the card",
                Read::ForWantOfRoom => "read where the title keeps it once the card has no room for its copy, from this size on",
                Read::InPlace => "read where the title keeps it, from this size on",
            }
        );
        chosen
    })
}

fn fits(len: usize) -> bool {
    (LEAST..=OWN).contains(&(len as u64)) && !crate::tape::on()
}

pub(super) fn first(len: usize) -> bool {
    fits(len) && chosen() == Read::InPlace
}

pub(super) fn rather_than_the_pc(len: usize) -> bool {
    fits(len) && chosen() == Read::ForWantOfRoom
}

static OPEN: Mutex<BTreeMap<usize, u32>> = Mutex::new(BTreeMap::new());
static ANY: AtomicBool = AtomicBool::new(false);

struct Open(std::ops::Range<usize>);

impl Open {
    fn new(at: usize, len: usize) -> Open {
        let grains = at / GRAIN as usize..(at + len) / GRAIN as usize;
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        for grain in grains.clone() {
            *open.entry(grain).or_default() += 1;
        }
        ANY.store(true, Relaxed);
        Open(grains)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        for grain in self.0.clone() {
            if let std::collections::btree_map::Entry::Occupied(mut times) = open.entry(grain) {
                *times.get_mut() -= 1;
                if *times.get() == 0 {
                    times.remove();
                }
            }
        }
        ANY.store(!open.is_empty(), Relaxed);
    }
}

pub(crate) fn meets(at: usize, len: usize) -> bool {
    let grains = at / GRAIN as usize..(at + len.max(1)).div_ceil(GRAIN as usize);
    ANY.load(Relaxed) && OPEN.lock().unwrap_or_else(|e| e.into_inner()).range(grains).next().is_some()
}

const EVER: usize = 0;
const HELD: usize = 1;
const HELD_BYTES: usize = 2;
const NOT_WHOLE: usize = 3;
const REFUSED_BY_THE_HOST: usize = 4;
const SPENT_US: usize = 5;
const LONGEST_US: usize = 6;
static COUNT: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

pub(crate) struct Place {
    buffer: ID3D12Resource,
    _heap: ID3D12Heap,
    open: Open,
    offset: u64,
    used: u64,
}

impl Place {
    pub(super) fn open(system: usize, used: usize) -> Option<Place> {
        let at = system & !(GRAIN as usize - 1);
        let len = (system + used + READ_PAST).next_multiple_of(GRAIN as usize) - at;
        if !crate::memory::pager::in_arena(at, len) {
            return None;
        }
        let began = std::time::Instant::now();
        let open = Open::new(at, len);
        if !crate::memory::pager::one_block_whole(at, len) || !private_committed(at, len) {
            COUNT[NOT_WHOLE].fetch_add(1, Relaxed);
            return None;
        }
        let made = placed(at, len);
        let spent = began.elapsed().as_micros() as u64;
        COUNT[SPENT_US].fetch_add(spent, Relaxed);
        COUNT[LONGEST_US].fetch_max(spent, Relaxed);
        match made {
            Ok((buffer, heap)) => {
                crate::host::name(&buffer, || format!("streamed geometry {system:#x}+{used:#x}, in place"));
                let place = Place { buffer, _heap: heap, open, offset: (system - at) as u64, used: used as u64 };
                COUNT[EVER].fetch_add(1, Relaxed);
                COUNT[HELD].fetch_add(1, Relaxed);
                COUNT[HELD_BYTES].fetch_add(place.used, Relaxed);
                Some(place)
            }
            Err(error) => {
                if COUNT[REFUSED_BY_THE_HOST].fetch_add(1, Relaxed) < 4 {
                    tracing::warn!(
                        at = format_args!("{at:#x}"),
                        len,
                        %error,
                        "pieces: the host would not open the title's memory for the card; a copy instead (said 4 times; counted)"
                    );
                }
                None
            }
        }
    }

    pub(crate) fn buffer(&self) -> &ID3D12Resource {
        &self.buffer
    }

    pub(crate) fn len(&self) -> u64 {
        self.open.0.len() as u64 * GRAIN
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        COUNT[HELD].fetch_sub(1, Relaxed);
        COUNT[HELD_BYTES].fetch_sub(self.used, Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Names {
    free: BTreeMap<u32, BTreeMap<u32, u32>>,
}

#[derive(Clone, Copy)]
pub(super) struct Name {
    pub(super) slot: u32,
    pub(super) offset: u64,
    first: u32,
    grains: u32,
}

impl Name {
    fn span(&self) -> (u64, u64) {
        let start = slot_address(self.slot) + u64::from(self.first) * GRAIN;
        (start, start + u64::from(self.grains) * GRAIN)
    }

    fn of<'a>(&self, shadows: &'a mut [Option<Copies>]) -> Option<&'a mut [Option<Arc<Shadow>>]> {
        let Some(Some(Copies::InPlace(named))) = shadows.get_mut(self.slot as usize) else { return None };
        named.get_mut(self.first as usize..(self.first + self.grains) as usize)
    }
}

impl State {
    pub(super) fn name(&mut self, place: Place) -> Option<Name> {
        let grains = place.open.0.len() as u32;
        let known = self.names.free.iter().find_map(|(&slot, free)| {
            let (&first, _) = free.iter().find(|&(_, &n)| n >= grains)?;
            Some((slot, first))
        });
        let (slot, first) = match known {
            Some(known) => known,
            None => {
                self.know_slots();
                let slot = self.free_slots(1)?;
                *SHADOWS.write().unwrap_or_else(|e| e.into_inner()).get_mut(slot as usize)? =
                    Some(Copies::InPlace(vec![None; (LARGE / GRAIN) as usize].into()));
                self.taken[slot as usize] = true;
                self.names.free.insert(slot, BTreeMap::from([(0, NAMED)]));
                (slot, 0)
            }
        };
        take_range(self.names.free.get_mut(&slot)?, first, grains);
        let name = Name { slot, first, grains, offset: u64::from(first) * GRAIN + place.offset };
        let (start, end) = name.span();
        let copy = Arc::new(Shadow::piece_in_place(place, start));
        if let Some(named) = name.of(&mut SHADOWS.write().unwrap_or_else(|e| e.into_inner())) {
            named.fill(Some(copy));
        }
        crate::submission::descriptor::stage::changed(start, end);
        Some(name)
    }

    pub(super) fn unname(&mut self, name: Name) {
        if let Some(free) = self.names.free.get_mut(&name.slot) {
            give(free, name.first, name.grains);
        }
        let gone = name.of(&mut SHADOWS.write().unwrap_or_else(|e| e.into_inner())).and_then(|named| {
            let copy = named.first_mut()?.take();
            named.fill(None);
            copy
        });
        let (start, end) = name.span();
        crate::submission::descriptor::stage::changed(start, end);
        self.closing.extend(gone);
    }
}

struct Closing(Vec<Arc<Shadow>>);

impl Drop for Closing {
    fn drop(&mut self) {
        self.0.iter().for_each(crate::memory::by_address::gone);
    }
}

pub(super) fn close(copies: Vec<Arc<Shadow>>) {
    if !copies.is_empty() {
        crate::host::let_go_apart(Closing(copies));
    }
}

pub(crate) fn line() {
    static SAID: Mutex<[u64; 5]> = Mutex::new([0; 5]);
    let [ever, held, bytes, not_whole, refused, spent, longest] = COUNT.each_ref().map(|n| n.load(Relaxed));
    let now = [ever, held, bytes, not_whole, refused];
    if std::mem::replace(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()), now) == now {
        return;
    }
    tracing::info!("streamed geometry in place: {held} pieces read where the title keeps them ({} MB); {ever} opened since \
         the start in {:.1} ms in all, {longest} us at most; copied instead: {not_whole} whose pages were not there whole, \
         {refused} the host refused",
        bytes >> 20,
        spent as f64 / 1e3
    );
}
