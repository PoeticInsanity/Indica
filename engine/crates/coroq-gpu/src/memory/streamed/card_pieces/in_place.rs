// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::gpu_upload::may_read_in_place;
use crate::memory::unified::{self, Span};

#[cfg(test)]
mod tests;

pub(super) const GRAIN: u64 = unified::GRAIN as u64;
const NAMED: u32 = ((LARGE - TAIL) / GRAIN) as u32;
const MOST: usize = 2 << 20;
const READ_PAST: usize = 256;
const REFUSALS: u64 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Read {
    Copied,
    InPlace,
}

const ON_SHARED_CHIPS: Read = Read::Copied;

fn asked(value: Option<&str>, shared: bool) -> Read {
    match value.map(str::trim) {
        Some("all") => Read::InPlace,
        _ if !shared => Read::Copied,
        Some("1") => Read::InPlace,
        Some("0") => Read::Copied,
        _ => ON_SHARED_CHIPS,
    }
}

fn switch() -> Option<String> {
    std::env::var("COROQ_GEOMETRY_IN_PLACE").ok()
}

fn chosen() -> Read {
    static CHOSEN: std::sync::OnceLock<Read> = std::sync::OnceLock::new();
    if let Some(&chosen) = CHOSEN.get() {
        return chosen;
    }
    let Some(host) = crate::host::host() else { return Read::Copied };
    *CHOSEN.get_or_init(|| {
        let shared = may_read_in_place(&host.device);
        let chosen = asked(switch().as_deref(), shared);
        tracing::info!(
            shared,
            "pieces: streamed geometry is {} (COROQ_GEOMETRY_IN_PLACE: 0 copied; 1 read where the title keeps it, on a chip \
             that shares the PC's memory; all, on every card, for trials)",
            match chosen {
                Read::Copied => "copied for the card",
                Read::InPlace => "read where the title keeps it",
            }
        );
        chosen
    })
}

pub(crate) fn on() -> bool {
    chosen() == Read::InPlace
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct Window {
    at: usize,
    len: usize,
}

impl Window {
    fn of((block, len): (usize, usize), system: usize, used: usize) -> Option<Window> {
        let end = system + used + READ_PAST;
        if end > block + len {
            return None;
        }
        let first = system - (system - block) % MOST;
        let last = (first + MOST).min(block + len);
        (end <= last).then_some(Window { at: first, len: last - first })
    }
}

pub(super) fn window(system: usize, used: usize) -> Option<Window> {
    let refused = COUNT[REFUSED_BY_THE_HOST].load(Relaxed) >= REFUSALS;
    let fits = (1..=OWN).contains(&(used as u64));
    if !on() || !unified::on() || !fits || refused || crate::tape::on() {
        return None;
    }
    Window::of(crate::memory::pager::block_of(system)?, system, used)
}

const EVER: usize = 0;
const HELD: usize = 1;
const HELD_BYTES: usize = 2;
const NOT_SHARED: usize = 3;
const REFUSED_BY_THE_HOST: usize = 4;
const PIECES: usize = 5;
const PIECES_BYTES: usize = 6;
static COUNT: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

pub(crate) struct Place {
    buffer: ID3D12Resource,
    span: Arc<Span>,
}

impl Place {
    pub(super) fn open(Window { at, len }: Window) -> Option<Place> {
        let Some(span) = unified::share(at, len) else {
            COUNT[NOT_SHARED].fetch_add(1, Relaxed);
            return None;
        };
        match span.buffer() {
            Ok(buffer) => {
                crate::host::name(&buffer, || format!("streamed geometry {at:#x}+{len:#x}, in place"));
                COUNT[EVER].fetch_add(1, Relaxed);
                COUNT[HELD].fetch_add(1, Relaxed);
                COUNT[HELD_BYTES].fetch_add(len as u64, Relaxed);
                Some(Place { buffer, span })
            }
            Err(error) => {
                let times = COUNT[REFUSED_BY_THE_HOST].fetch_add(1, Relaxed) + 1;
                tracing::warn!(
                    at = format_args!("{at:#x}"),
                    len,
                    %error,
                    "pieces: the host made no buffer over the title's memory; a copy instead ({times}; after {REFUSALS} it is \
                     asked no more)"
                );
                None
            }
        }
    }

    pub(crate) fn buffer(&self) -> &ID3D12Resource {
        &self.buffer
    }

    pub(crate) fn len(&self) -> u64 {
        self.span.len() as u64
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        COUNT[HELD].fetch_sub(1, Relaxed);
        COUNT[HELD_BYTES].fetch_sub(self.len(), Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Names {
    free: BTreeMap<u32, BTreeMap<u32, u32>>,
    open: BTreeMap<Window, Named>,
}

impl Names {
    pub(super) fn knows(&self, window: &Window) -> bool {
        self.open.contains_key(window)
    }
}

struct Named {
    name: Name,
    pieces: u32,
}

#[derive(Clone, Copy)]
struct Name {
    slot: u32,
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
    fn nothing_at(&self, address: u64, used: usize) -> bool {
        let last = self.pieces.range(..address + used as u64).next_back();
        last.is_none_or(|(&at, piece)| at + piece.used.max(1) as u64 <= address)
    }

    pub(super) fn join(
        &mut self,
        window: Window,
        place: Option<Place>,
        system: usize,
        used: usize,
    ) -> Option<(u32, u64)> {
        if !self.names.knows(&window) {
            let name = self.name(place?)?;
            self.names.open.insert(window, Named { name, pieces: 0 });
        }
        let Name { slot, first, .. } = self.names.open.get(&window)?.name;
        let offset = u64::from(first) * GRAIN + (system - window.at) as u64;
        if !self.nothing_at(slot_address(slot) + offset, used) {
            return None;
        }
        self.names.open.get_mut(&window)?.pieces += 1;
        COUNT[PIECES].fetch_add(1, Relaxed);
        COUNT[PIECES_BYTES].fetch_add(used as u64, Relaxed);
        Some((slot, offset))
    }

    pub(super) fn leave(&mut self, window: Window, used: usize) {
        COUNT[PIECES].fetch_sub(1, Relaxed);
        COUNT[PIECES_BYTES].fetch_sub(used as u64, Relaxed);
        let Some(named) = self.names.open.get_mut(&window) else { return };
        named.pieces -= 1;
        if named.pieces == 0 {
            let name = named.name;
            self.names.open.remove(&window);
            self.unname(name);
        }
    }

    fn name(&mut self, place: Place) -> Option<Name> {
        let grains = (place.len() / GRAIN) as u32;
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
        let name = Name { slot, first, grains };
        let (start, end) = name.span();
        let copy = Arc::new(Shadow::piece_in_place(place, start));
        if let Some(named) = name.of(&mut SHADOWS.write().unwrap_or_else(|e| e.into_inner())) {
            named.fill(Some(copy));
        }
        crate::submission::descriptor::stage::changed(start, end);
        Some(name)
    }

    fn unname(&mut self, name: Name) {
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
    let [ever, held, open, not_shared, refused, pieces, bytes] = COUNT.each_ref().map(|n| n.load(Relaxed));
    let now = [ever, pieces, bytes, not_shared, refused];
    if std::mem::replace(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()), now) == now {
        return;
    }
    tracing::info!(
        "streamed geometry in place: {pieces} pieces read where the title keeps them ({} MB), in {held} ranges of its \
         memory ({} MB), {ever} since the start; copied instead: {not_shared} whose memory could not be moved, {refused} the \
         host refused",
        bytes >> 20,
        open >> 20,
    );
}
