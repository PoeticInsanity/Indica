// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

use windows::Win32::Graphics::Direct3D12::{ID3D12CommandList, ID3D12Resource};

use super::{PIECE, Stands, Thing, Torn, Written, farthest, read_back, stands};
use crate::host::{Host, retire};
use crate::memory::fed_heap::{self, image_heaps};
use crate::memory::host_pools::Pool;

pub(super) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_BONES_READ";
const NAME: &str = "layer: bodies drawn from where an earlier image was posed, read behind the lists that draw them";

pub(super) type Place = (u64, usize);
pub(super) type Posed = Vec<(Place, Arc<[u8]>)>;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var(SWITCH).map_or(true, |value| value.trim() != "0"))
}

struct Body {
    at: u64,
    from: usize,
    as_sent: Arc<[u8]>,
}

pub(super) struct Behind {
    number: u64,
    bodies: Vec<Body>,
    len: usize,
    back: ID3D12Resource,
}

unsafe impl Send for Behind {}
unsafe impl Sync for Behind {}

impl Drop for Behind {
    fn drop(&mut self) {
        retire(self.back.clone());
    }
}

pub(super) fn posed_earlier(drawn: impl Iterator<Item = Place>, now: &mut Vec<(Place, Arc<[u8]>)>) {
    let pieces = image_heaps::pieces_in_turn(&(0..u64::MAX));
    let piece = |(at, len): Place| pieces.iter().position(|piece| piece.start <= at && at + len as u64 <= piece.end);
    let mut many = vec![0; pieces.len()];
    drawn.filter_map(|place| Some((piece(place)?, place.1))).for_each(|(piece, len)| many[piece] += len);
    let own = (0..pieces.len()).max_by_key(|&piece| many[piece]);
    now.retain(|&(place, _)| piece(place).is_some_and(|piece| Some(piece) != own));
}

impl Behind {
    pub(super) fn recorded(host: &Host, number: u64, drawn: Vec<(Place, Arc<[u8]>)>) -> Option<(Behind, ID3D12CommandList)> {
        let &((at, len), _) = drawn.first()?;
        let copy = fed_heap::copy_holding(at, len as u64)?;
        let (mut len, mut bodies) = (0, Vec::with_capacity(drawn.len()));
        for ((at, _), as_sent) in drawn {
            bodies.push(Body { at, from: len, as_sent });
            len += bodies.last()?.as_sent.len();
        }
        let places = bodies.iter().map(|body| copy.offset_in(body.at)).collect::<Option<Vec<_>>>()?;
        let back = host.read_back_buffer(Pool::ReadBack, len as u64)?;
        let behind = Behind { number, bodies, len, back };
        let list = host.recorded_beside(number, NAME, vec![copy.clone()], |list| {
            for (body, &at) in behind.bodies.iter().zip(&places) {
                unsafe { list.CopyBufferRegion(&behind.back, body.from as u64, &copy.buffer, at, body.as_sent.len() as u64) };
            }
        })?;
        Some((behind, list))
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn on_the_card(&self) -> Option<Vec<u8>> {
        read_back(&self.back, self.len)
    }
}

pub(super) enum AsDrawn {
    Right,
    Otherwise { torn: Torn, far: f32, number: u64 },
    Earlier,
    Unknown,
}

fn is_posed(at: u64, card: &[u8], posed: &[Posed]) -> bool {
    let end = at + card.len() as u64;
    let same = |&((from, len), ref bytes): &(Place, Arc<[u8]>)| {
        from <= at && end <= from + len as u64 && bytes[(at - from) as usize..][..card.len()] == *card
    };
    posed.iter().flatten().any(same)
}

pub(super) fn as_drawn(
    (thing, draws): (&Thing, u32), [title, now]: [&[u8]; 2], (behind, posed): (&[(Arc<Behind>, Vec<u8>)], &[Posed]),
    written: &VecDeque<Written>,
) -> AsDrawn {
    let (mut right, mut earlier, end) = (0, 0, thing.at + thing.len as u64);
    for (behind, card) in behind {
        for body in &behind.bodies {
            let (from, to) = (body.at.max(thing.at), (body.at + body.as_sent.len() as u64).min(end));
            if from >= to {
                continue;
            }
            let there = |of: &[u8], at: u64| of[(from - at) as usize..(to - at) as usize].to_vec();
            let (as_sent, card) = (there(&body.as_sent, body.at), there(&card[body.from..], body.at));
            let (title, now) = (there(title, thing.at), there(now, thing.at));
            match stands(from, [&title, &card, &now], Some(&as_sent), written) {
                Stands::Otherwise(torn) if torn.by_us + torn.by_others == 0 => {}
                Stands::Otherwise(_) if is_posed(from, &card, posed) => earlier += 1,
                Stands::Otherwise(torn) => {
                    let before = (from - thing.at) as usize / PIECE;
                    let pieces = torn.pieces.start + before..torn.pieces.end + before;
                    let torn = Torn { pieces, ..torn };
                    return AsDrawn::Otherwise { torn, far: farthest(&as_sent, &card), number: behind.number };
                }
                Stands::AsItIs | Stands::AsSent => right += 1,
            }
        }
    }
    match (right, earlier) {
        (_, 1..) => AsDrawn::Earlier,
        _ if draws != 0 && right == draws => AsDrawn::Right,
        _ => AsDrawn::Unknown,
    }
}
