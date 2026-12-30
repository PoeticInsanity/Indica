// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CStr, CString};

use crate::presentation::upscale::nr::unlock::zstd;

const MAGIC: [u8; 4] = *b"CQI8";
const VERSION: u32 = 1;
const HEAD: usize = 16;
const NAME: usize = 52;
const ENTRY: usize = NAME + 44;
const MOST_PLAIN: usize = 16 << 20;

pub(super) const TABLES: usize = 3;
pub(super) const MOST_GIVEN: usize = 512 - 8 * TABLES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Set {
    pub(super) performance: bool,
    pub(super) generation: u32,
    pub(super) network: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Piece {
    at: usize,
    stored: usize,
    plain: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Lighter {
    pub(super) kernel: Piece,
    pub(super) weights: Piece,
    pub(super) tables: [u32; TABLES],
    pub(super) given: usize,
    pub(super) weights_at: usize,
    pub(super) block: Option<[u32; 3]>,
}

impl Lighter {
    fn holds(&self, room: usize) -> bool {
        let inside = |piece: &Piece| {
            piece.at.checked_add(piece.stored).is_some_and(|end| end <= room) && (1..=MOST_PLAIN).contains(&piece.plain)
        };
        inside(&self.kernel)
            && inside(&self.weights)
            && self.tables.iter().all(|&at| (at as usize) < self.weights.plain && at.is_multiple_of(16))
            && self.given.is_multiple_of(8)
            && self.given <= MOST_GIVEN
            && self.weights_at.is_multiple_of(8)
            && self.weights_at + 8 <= self.given
            && self.block.is_none_or(|threads| !threads.contains(&0))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pass {
    set: Set,
    launch: usize,
    pub(super) name: CString,
    pub(super) lighter: Option<Lighter>,
}

fn pass(entry: &[u8], room: usize) -> Option<Pass> {
    let numbers: Vec<usize> =
        entry[4..NAME].chunks_exact(4).map(|four| u32::from_le_bytes(four.try_into().unwrap_or_default()) as usize).collect();
    let piece = |from: usize| Piece { at: numbers[from], stored: numbers[from + 1], plain: numbers[from + 2] };
    let lighter = Lighter {
        kernel: piece(0),
        weights: piece(3),
        tables: [6, 7, 8].map(|i| numbers[i] as u32),
        given: numbers[9],
        weights_at: numbers[10],
        block: Some(numbers[11]).filter(|&packed| packed != 0).map(|packed| [0, 10, 20].map(|by| (packed >> by) as u32 & 1023)),
    };
    let lighter = numbers.iter().any(|&number| number != 0).then_some(lighter);
    let name = CStr::from_bytes_until_nul(&entry[NAME..]).ok().filter(|name| !name.is_empty())?.to_owned();
    let set = Set { performance: entry[0] != 0, generation: entry[1].into(), network: entry[2] };
    lighter.is_none_or(|lighter| lighter.holds(room)).then(|| Pass { set, launch: entry[3].into(), name, lighter })
}

pub(super) struct Pack {
    bytes: Vec<u8>,
    pieces: usize,
    passes: Vec<Pass>,
}

impl Pack {
    pub(super) fn of(bytes: Vec<u8>) -> Option<Pack> {
        let number = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
        let (count, size) = (number(8)?, number(12)?);
        if bytes[..4] != MAGIC || number(4)? != VERSION as usize || count.checked_mul(ENTRY)? != size {
            return None;
        }
        let pieces = HEAD.checked_add(size)?;
        let entries = bytes.get(HEAD..pieces)?.chunks_exact(ENTRY);
        let passes = entries.map(|entry| pass(entry, bytes.len() - pieces)).collect::<Option<Vec<_>>>()?;
        Some(Pack { bytes, pieces, passes })
    }

    pub(super) fn sequence(&self, set: Set) -> Option<Vec<&Pass>> {
        let passes: Vec<&Pass> = self.passes.iter().filter(|pass| pass.set == set).collect();
        let in_order = passes.iter().enumerate().all(|(at, pass)| pass.launch == at);
        (!passes.is_empty() && in_order).then_some(passes)
    }

    pub(super) fn plain(&self, piece: Piece) -> Option<Vec<u8>> {
        let from = self.pieces + piece.at;
        zstd::decompress(self.bytes.get(from..from + piece.stored)?, piece.plain)
    }
}

#[cfg(test)]
pub(super) mod made {
    use super::*;

    pub(in super::super) struct Told<'a> {
        pub(in super::super) set: Set,
        pub(in super::super) launch: u8,
        pub(in super::super) name: &'a CStr,
        pub(in super::super) lighter: Option<(&'a [u8], &'a [u8], [u32; TABLES + 3])>,
    }

    fn frame(plain: &[u8]) -> Vec<u8> {
        let size = plain.len() as u32;
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0xA0];
        frame.extend_from_slice(&size.to_le_bytes());
        frame.extend_from_slice(&((size << 3) | 1).to_le_bytes()[..3]);
        frame.extend_from_slice(plain);
        frame
    }

    pub(in super::super) fn pack(passes: &[Told]) -> Vec<u8> {
        let (mut table, mut pieces) = (Vec::new(), Vec::new());
        for told in passes {
            table.extend_from_slice(&[told.set.performance.into(), told.set.generation as u8, told.set.network, told.launch]);
            let mut numbers = [0u32; 12];
            if let Some((kernel, weights, rest)) = told.lighter {
                for (at, plain) in [(0, kernel), (3, weights)] {
                    let frame = frame(plain);
                    numbers[at..at + 3].copy_from_slice(&[pieces.len(), frame.len(), plain.len()].map(|n| n as u32));
                    pieces.extend_from_slice(&frame);
                }
                numbers[6..].copy_from_slice(&rest);
            }
            table.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
            let mut name = told.name.to_bytes().to_vec();
            name.resize(ENTRY - NAME, 0);
            table.extend_from_slice(&name);
        }
        let mut bytes = MAGIC.to_vec();
        bytes.extend([VERSION, passes.len() as u32, table.len() as u32].iter().flat_map(|number| number.to_le_bytes()));
        [bytes, table, pieces].concat()
    }
}

#[cfg(test)]
mod tests {
    use super::made::{Told, pack};
    use super::*;

    const SET: Set = Set { performance: false, generation: 86, network: b'F' };
    const WEIGHTS: [u8; 96] = [7; 96];

    fn told(launch: u8, name: &CStr, rest: [u32; TABLES + 2], block: u32) -> Told<'_> {
        let [chains, sites, decodes, given, weights_at] = rest;
        let rest = [chains, sites, decodes, given, weights_at, block];
        Told { set: SET, launch, name, lighter: Some((b"kernel", &WEIGHTS, rest)) }
    }

    #[test]
    fn a_pack_gives_each_pass_its_kernel_its_weights_and_its_places() {
        let left = Told { set: SET, launch: 0, name: c"left to NVIDIA", lighter: None };
        let other = Told { set: Set { performance: true, ..SET }, launch: 0, name: c"other", lighter: None };
        let pack = Pack::of(pack(&[left, told(1, c"ours", [32, 48, 64, 104, 24], 32 | 1 << 10 | 2 << 20), other])).expect("a pack");
        let sequence = pack.sequence(SET).expect("its passes");
        assert_eq!(sequence.iter().map(|pass| pass.name.as_c_str()).collect::<Vec<_>>(), [c"left to NVIDIA", c"ours"]);
        assert!(sequence[0].lighter.is_none());
        let ours = sequence[1].lighter.as_ref().expect("ours");
        assert_eq!((ours.tables, ours.given, ours.weights_at, ours.block), ([32, 48, 64], 104, 24, Some([32, 1, 2])));
        assert_eq!(pack.plain(ours.kernel).expect("a kernel"), b"kernel");
        assert_eq!(pack.plain(ours.weights).expect("weights"), WEIGHTS);
        assert!(pack.sequence(Set { generation: 75, ..SET }).is_none());
    }

    #[test]
    fn a_pack_that_does_not_hold_together_is_refused() {
        let whole = pack(&[told(0, c"ours", [32, 48, 64, 104, 24], 0)]);
        let read = Pack::of(whole.clone()).expect("a pack");
        assert!(read.sequence(SET).is_some_and(|passes| passes[0].lighter.is_some_and(|ours| ours.block.is_none())));
        assert!(Pack::of(whole[..whole.len() - 1].to_vec()).is_none(), "cut short");
        assert!(Pack::of(whole[..HEAD].to_vec()).is_none() && Pack::of(Vec::new()).is_none());
        for (at, wrong) in [(0, b'X'), (4, 2), (8, 2), (12, 95)] {
            let mut changed = whole.clone();
            changed[at] = wrong;
            assert!(Pack::of(changed).is_none(), "byte {at}");
        }
        for rest in [[96, 48, 64, 104, 24], [33, 48, 64, 104, 24], [32, 48, 64, 105, 24], [32, 48, 64, 104, 104], [32, 48, 64, 496, 24]] {
            assert!(Pack::of(pack(&[told(0, c"ours", rest, 0)])).is_none(), "{rest:?}");
        }
        assert!(Pack::of(pack(&[told(0, c"ours", [32, 48, 64, 104, 24], 32 | 2 << 20)])).is_none(), "a block of no thread");
        assert!(Pack::of(pack(&[told(0, c"", [32, 48, 64, 104, 24], 0)])).is_none(), "no name");
        let missing = Pack::of(pack(&[told(1, c"ours", [32, 48, 64, 104, 24], 0)])).expect("read");
        assert!(missing.sequence(SET).is_none(), "its first pass is not there");
    }
}
