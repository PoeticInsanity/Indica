// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::tape::Run;

pub(crate) const ROW: usize = 7;

const PIECE: u32 = 24;
const NOT_SENT: u32 = 25;

pub(crate) fn range() -> [u64; 4] {
    let [base, len] = RANGE.each_ref().map(|n| n.load(Relaxed));
    let [placed, vertex] = CLASSES.each_ref().map(|n| n.load(Relaxed) as u64);
    [base, len, placed, vertex]
}

pub(crate) fn rows() -> (Vec<u64>, Vec<Run>) {
    let (mut words, mut runs) = (Vec::new(), Vec::new());
    let held = state();
    let Some(state) = held.as_ref() else { return (words, runs) };
    let shadows = SHADOWS.read().unwrap_or_else(|e| e.into_inner());
    for (&address, piece) in &state.pieces {
        let what = u64::from(piece.bind) | (piece.kind as u64) << 16 | u64::from(piece.written) << 24 | u64::from(!piece.sent) << NOT_SENT;
        let [system, used, object] = [piece.system, piece.used, piece.object].map(|n| n as u64);
        words.extend([address, piece.id, piece.len, system, used, object, what]);
        let slot = shadows.get(piece.slot as usize).and_then(Option::as_ref);
        let (Some(buffer), Some(shadow)) = (state.buffers.get(&piece.slot), slot) else { continue };
        runs.push(Run {
            owner: piece.id as u32,
            class: PIECE,
            flags: u32::from(piece.written),
            at: address,
            len: piece.used as u64,
            buffer: buffer.resource.clone(),
            offset: piece.offset,
            unlike: false,
            kept: shadow.clone(),
        });
    }
    (words, runs)
}

pub(crate) fn opened([base, len, placed, vertex]: [u64; 4]) {
    if len != 0 {
        open(base as usize, len as usize);
        classes(placed as usize, vertex as usize);
    }
}

impl State {
    fn at_the_same_place(&mut self, address: u64, len: u64) -> Option<(u32, u64, Option<crate::memory::sparse::Span>)> {
        let slot = slot_of(address);
        let offset = address - slot_address(slot);
        let own = len > OWN;
        if !self.buffers.contains_key(&slot) {
            let size = if own { (len + TAIL).next_multiple_of(1 << 16) } else { LARGE };
            self.new_buffer(Some(slot), size.div_ceil(LARGE) as u32, size, !own)?;
        }
        let buffer = self.buffers.get_mut(&slot)?;
        let Some(space) = buffer.space.as_mut() else { return own.then_some((slot, 0, None)) };
        let (first, n) = ((offset / UNIT) as u32, (len / UNIT) as u32);
        if !space.free.range(..=first).next_back().is_some_and(|(&at, &free)| first + n <= at + free) {
            return None;
        }
        space.take(first, n);
        let span = match &buffer.sparse {
            Some(sparse) => match sparse.span(offset, len) {
                Some(span) => Some(span),
                None => {
                    space.release(first, n, 0);
                    return None;
                }
            },
            None => None,
        };
        Some((slot, offset, span))
    }
}

fn put(address: u64, [id, len, system, used, object, what]: [u64; 6]) -> bool {
    let [system, used, object] = [system, used, object].map(|n| n as usize);
    let mut held = state();
    let state = held.get_or_insert_with(State::default);
    state.settle();
    let Some((slot, offset, span)) = state.at_the_same_place(address, len) else { return false };
    let kind = match what >> 16 & 0xff {
        0 => Kind::Placed,
        1 => Kind::VertexCopy,
        _ => Kind::Other,
    };
    let piece = Piece {
        id,
        slot,
        offset,
        len,
        system,
        used,
        object,
        bind: what as u16,
        kind,
        sent: what >> NOT_SENT & 1 == 0,
        written: what >> 24 & 1 != 0,
        read: Default::default(),
        lately: Default::default(),
        aside: Default::default(),
        span,
        #[cfg(feature = "diagnostics")]
        bound: false,
    };
    state.pieces.insert(address, piece);
    state.next_id = state.next_id.max(id);
    for part in system / REACH..=(system + used.max(1) - 1) / REACH {
        state.by_system.entry(part).or_default().push(address);
    }
    state.by_object.insert(object, address);
    true
}

pub(crate) fn stand(words: &[u64]) -> [usize; 2] {
    let mut done = [0; 2];
    for row in words.as_chunks::<ROW>().0 {
        let [address, rest @ ..] = *row;
        done[usize::from(!put(address, rest))] += 1;
    }
    done
}

pub(crate) fn made_again([address, object, vtable, system, len, bind, id]: [u64; 7]) -> bool {
    let what = bind | (kind_of(vtable as usize) as u64) << 16 | u64::from(len != 0) << NOT_SENT;
    let piece = [id, len.max(1).next_multiple_of(UNIT), system, len, object, what];
    put(address, piece) || crate::host::idle() && put(address, piece)
}

pub(crate) fn filled_again(at: u64, id: u64, bytes: &[u8]) -> bool {
    let held = |state: &State| state.at(at).filter(|(_, piece)| piece.id as u32 == id as u32).map(|(&start, piece)| (start, piece.id));
    let found = state().as_ref().and_then(held);
    match found {
        Some((start, id)) if !bytes.is_empty() => {
            bytes_up(start, id, bytes.len(), at - start, |into| into.copy_from_slice(bytes))
        }
        _ => false,
    }
}
