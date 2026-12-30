// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const MAGIC: u32 = 0xFD2F_B528;
const MOST_IN_A_BLOCK: usize = 128 << 10;
const MOST_HUFFMAN_BITS: u32 = 11;

const LITERALS: Kind = Kind {
    most: 9,
    codes: 36,
    shared: (6, &[
        4, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 2, 1, 1, 1, 1, 1, -1, -1, -1, -1,
    ]),
};
const OFFSETS: Kind = Kind {
    most: 8,
    codes: 32,
    shared: (5, &[1, 1, 1, 1, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1]),
};
const MATCHES: Kind = Kind {
    most: 9,
    codes: 53,
    shared: (6, &[
        1, 4, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
        1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1, -1, -1,
    ]),
};

const LITERAL_STEPS: [(u32, u32); 20] = [
    (16, 1), (18, 1), (20, 1), (22, 1), (24, 2), (28, 2), (32, 3), (40, 3), (48, 4), (64, 6), (128, 7), (256, 8), (512, 9),
    (1024, 10), (2048, 11), (4096, 12), (8192, 13), (16384, 14), (32768, 15), (65536, 16),
];
const MATCH_STEPS: [(u32, u32); 21] = [
    (35, 1), (37, 1), (39, 1), (41, 1), (43, 2), (47, 2), (51, 3), (59, 3), (67, 4), (83, 4), (99, 5), (131, 7), (259, 8),
    (515, 9), (1027, 10), (2051, 11), (4099, 12), (8195, 13), (16387, 14), (32771, 15), (65539, 16),
];

fn literal_length(code: u8) -> (u32, u32) {
    let code = u32::from(code);
    code.checked_sub(16).map_or((code, 0), |at| LITERAL_STEPS[at as usize])
}

fn match_length(code: u8) -> (u32, u32) {
    let code = u32::from(code);
    code.checked_sub(32).map_or((code + 3, 0), |at| MATCH_STEPS[at as usize])
}

struct Forward<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Forward<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let taken = self.data.get(self.at..self.at.checked_add(count)?)?;
        self.at += count;
        Some(taken)
    }

    fn number(&mut self, bytes: usize) -> Option<u64> {
        Some(self.take(bytes)?.iter().rev().fold(0, |value, &byte| (value << 8) | u64::from(byte)))
    }

    fn rest(&self) -> &'a [u8] {
        &self.data[self.at..]
    }
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn peek(&self, count: u32) -> u32 {
        let mut value = 0u64;
        for (i, &byte) in self.data.iter().skip(self.at / 8).take(5).enumerate() {
            value |= u64::from(byte) << (8 * i);
        }
        (value >> (self.at % 8)) as u32 & ((1u32 << count) - 1)
    }

    fn read(&mut self, count: u32) -> u32 {
        let value = self.peek(count);
        self.at += count as usize;
        value
    }

    fn whole_bytes(&self) -> Option<usize> {
        let bytes = self.at.div_ceil(8);
        (bytes <= self.data.len()).then_some(bytes)
    }
}

struct Backward<'a> {
    data: &'a [u8],
    left: i64,
}

impl<'a> Backward<'a> {
    fn new(data: &'a [u8]) -> Option<Self> {
        let marker = data.last()?.checked_ilog2()?;
        Some(Self { data, left: (data.len() as i64 - 1) * 8 + i64::from(marker) })
    }

    fn at(&self, from: i64) -> u64 {
        let start = (from >> 3) as usize;
        if let Some(eight) = self.data.get(start..start + 8) {
            return u64::from_le_bytes(eight.try_into().unwrap_or_default()) >> (from & 7);
        }
        let near = self.data.get(start..).unwrap_or_default();
        near.iter().rev().fold(0, |value, &byte| (value << 8) | u64::from(byte)) >> (from & 7)
    }

    fn peek(&self, count: u32) -> u32 {
        let from = self.left - i64::from(count);
        let value = if from >= 0 {
            self.at(from)
        } else if self.left > 0 {
            (self.at(0) & ((1 << self.left) - 1)) << -from
        } else {
            0
        };
        (value & ((1u64 << count) - 1)) as u32
    }

    fn read(&mut self, count: u32) -> u32 {
        let value = self.peek(count);
        self.left -= i64::from(count);
        value
    }
}

#[derive(Clone, Copy, Default)]
struct Cell {
    symbol: u8,
    bits: u8,
    base: u16,
}

#[derive(Clone)]
struct States {
    log: u32,
    cells: Vec<Cell>,
}

impl States {
    fn new(log: u32, shares: &[i16]) -> Option<Self> {
        let size = 1usize << log;
        let mut cells = vec![Cell::default(); size];
        let mut next = [0u16; 256];
        let mut high = size;
        for (symbol, &share) in shares.iter().enumerate() {
            next[symbol] = share.unsigned_abs();
            if share < 0 {
                high = high.checked_sub(1)?;
                cells[high].symbol = symbol as u8;
            }
        }
        let step = (size >> 1) + (size >> 3) + 3;
        let mut at = 0;
        for (symbol, &share) in shares.iter().enumerate() {
            for _ in 0..share.max(0) {
                cells.get_mut(at).filter(|_| at < high)?.symbol = symbol as u8;
                loop {
                    at = (at + step) & (size - 1);
                    if at < high {
                        break;
                    }
                }
            }
        }
        if at != 0 {
            return None;
        }
        for cell in &mut cells {
            let state = &mut next[usize::from(cell.symbol)];
            let bits = log - state.checked_ilog2()?;
            cell.bits = bits as u8;
            cell.base = ((usize::from(*state) << bits) - size) as u16;
            *state += 1;
        }
        Some(Self { log, cells })
    }

    fn one(symbol: u8) -> Self {
        Self { log: 0, cells: vec![Cell { symbol, bits: 0, base: 0 }] }
    }

    fn read(data: &[u8], most: u32, symbols: usize) -> Option<(Self, usize)> {
        let mut bits = Bits { data, at: 0 };
        let log = bits.read(4) + 5;
        if log > most {
            return None;
        }
        let mut left = 1i32 << log;
        let mut shares = Vec::with_capacity(symbols);
        while left > 0 {
            if shares.len() >= symbols {
                return None;
            }
            let wide = (left + 1).ilog2() + 1;
            let value = bits.peek(wide);
            let low = value & ((1 << (wide - 1)) - 1);
            let short = (1 << wide) - 1 - (left as u32 + 1);
            let value = if low < short {
                bits.at += wide as usize - 1;
                low
            } else {
                bits.at += wide as usize;
                if value >> (wide - 1) != 0 { value - short } else { value }
            };
            let share = value as i16 - 1;
            left -= i32::from(share.unsigned_abs());
            shares.push(share);
            while share == 0 {
                let more = bits.read(2);
                shares.extend(std::iter::repeat_n(0, more as usize));
                if more != 3 {
                    break;
                }
            }
        }
        if left != 0 || shares.len() > symbols {
            return None;
        }
        Some((Self::new(log, &shares)?, bits.whole_bytes()?))
    }

    fn start(&self, bits: &mut Backward) -> usize {
        bits.read(self.log) as usize
    }

    fn step(&self, state: usize, bits: &mut Backward) -> usize {
        let cell = self.cells[state];
        usize::from(cell.base) + bits.read(u32::from(cell.bits)) as usize
    }
}

struct Kind {
    most: u32,
    codes: usize,
    shared: (u32, &'static [i16]),
}

impl Kind {
    fn states(&self, mode: u8, from: &mut Forward, kept: &mut Option<States>) -> Option<()> {
        *kept = Some(match mode {
            0 => States::new(self.shared.0, self.shared.1)?,
            1 => States::one(*from.take(1)?.first().filter(|&&code| usize::from(code) < self.codes)?),
            2 => {
                let (states, bytes) = States::read(from.rest(), self.most, self.codes)?;
                from.take(bytes)?;
                states
            }
            _ => kept.take()?,
        });
        Some(())
    }
}

struct Huffman {
    bits: u32,
    cells: Vec<(u8, u8)>,
}

impl Huffman {
    fn read(from: &mut Forward) -> Option<Self> {
        let head = usize::from(*from.take(1)?.first()?);
        let mut weights = if head < 128 {
            Self::packed_weights(from.take(head)?)?
        } else {
            let count = head - 127;
            let pairs = from.take(count.div_ceil(2))?;
            pairs.iter().flat_map(|&pair| [pair >> 4, pair & 15]).take(count).collect()
        };
        let sum = weights.iter().map(|&w| if w == 0 { 0 } else { 1u32 << (w - 1) }).sum::<u32>();
        let bits = sum.checked_ilog2()? + 1;
        let missing = (1u32 << bits) - sum;
        if bits > MOST_HUFFMAN_BITS || !missing.is_power_of_two() || weights.iter().any(|&w| u32::from(w) > bits) {
            return None;
        }
        weights.push(missing.ilog2() as u8 + 1);
        let mut cells = Vec::with_capacity(1 << bits);
        for weight in 1..=bits as u8 {
            for (symbol, _) in weights.iter().enumerate().filter(|&(_, &w)| w == weight) {
                let cell = (u8::try_from(symbol).ok()?, bits as u8 + 1 - weight);
                cells.extend(std::iter::repeat_n(cell, 1 << (weight - 1)));
            }
        }
        (cells.len() == 1 << bits).then_some(Self { bits, cells })
    }

    fn packed_weights(data: &[u8]) -> Option<Vec<u8>> {
        let (states, bytes) = States::read(data, 6, 13)?;
        let mut bits = Backward::new(&data[bytes..])?;
        let mut state = [states.start(&mut bits), states.start(&mut bits)];
        let mut weights = Vec::with_capacity(256);
        for turn in 0.. {
            let mine = turn % 2;
            weights.push(states.cells[state[mine]].symbol);
            if weights.len() > 255 {
                return None;
            }
            state[mine] = states.step(state[mine], &mut bits);
            if bits.left < 0 {
                weights.push(states.cells[state[1 - mine]].symbol);
                break;
            }
        }
        Some(weights)
    }

    fn decode(&self, data: &[u8], count: usize, out: &mut Vec<u8>) -> Option<()> {
        let mut bits = Backward::new(data)?;
        for _ in 0..count {
            let (symbol, taken) = self.cells[bits.peek(self.bits) as usize];
            bits.left -= i64::from(taken);
            out.push(symbol);
        }
        (bits.left == 0).then_some(())
    }
}

#[derive(Default)]
struct Kept {
    huffman: Option<Huffman>,
    lengths: Option<States>,
    offsets: Option<States>,
    matches: Option<States>,
    back: [usize; 3],
}

fn literals(from: &mut Forward, huffman: &mut Option<Huffman>) -> Option<Vec<u8>> {
    let head = *from.rest().first()?;
    let (kind, form) = (head & 3, head >> 2 & 3);
    if kind < 2 {
        let (bytes, shift) = [(1, 3), (2, 4), (1, 3), (3, 4)][usize::from(form)];
        let count = (from.number(bytes)? >> shift) as usize;
        if count > MOST_IN_A_BLOCK {
            return None;
        }
        return Some(if kind == 0 { from.take(count)?.to_vec() } else { vec![*from.take(1)?.first()?; count] });
    }
    let (bytes, wide) = [(3, 10), (3, 10), (4, 14), (5, 18)][usize::from(form)];
    let head = from.number(bytes)? >> 4;
    let count = (head & ((1 << wide) - 1)) as usize;
    let mut packed = Forward { data: from.take((head >> wide) as usize)?, at: 0 };
    if count > MOST_IN_A_BLOCK {
        return None;
    }
    if kind == 2 {
        *huffman = Some(Huffman::read(&mut packed)?);
    }
    let table = huffman.as_ref()?;
    let mut out = Vec::with_capacity(count);
    if form == 0 {
        table.decode(packed.rest(), count, &mut out)?;
        return Some(out);
    }
    let sizes = [packed.number(2)?, packed.number(2)?, packed.number(2)?];
    let each = count.div_ceil(4);
    for size in sizes {
        table.decode(packed.take(size as usize)?, each, &mut out)?;
    }
    table.decode(packed.rest(), count.checked_sub(3 * each)?, &mut out)?;
    Some(out)
}

fn offset(value: usize, no_literals: bool, back: &mut [usize; 3]) -> Option<usize> {
    let from = match value {
        0 => return None,
        1..=3 => value - 1 + usize::from(no_literals),
        _ => {
            *back = [value - 3, back[0], back[1]];
            return Some(value - 3);
        }
    };
    let chosen = if from == 3 { back[0].checked_sub(1).filter(|&o| o != 0)? } else { back[from] };
    match from {
        0 => {}
        1 => back.swap(0, 1),
        _ => *back = [chosen, back[0], back[1]],
    }
    Some(chosen)
}

fn block(data: &[u8], kept: &mut Kept, out: &mut Vec<u8>, most: usize) -> Option<()> {
    let mut from = Forward { data, at: 0 };
    let literals = literals(&mut from, &mut kept.huffman)?;
    let count = match from.number(1)? as usize {
        0 => {
            out.extend_from_slice(&literals);
            return (from.rest().is_empty() && out.len() <= most).then_some(());
        }
        few @ 1..=127 => few,
        255 => from.number(2)? as usize + 0x7F00,
        high => ((high - 128) << 8) + from.number(1)? as usize,
    };
    let modes = from.number(1)? as u8;
    if modes & 3 != 0 {
        return None;
    }
    LITERALS.states(modes >> 6, &mut from, &mut kept.lengths)?;
    OFFSETS.states(modes >> 4 & 3, &mut from, &mut kept.offsets)?;
    MATCHES.states(modes >> 2 & 3, &mut from, &mut kept.matches)?;
    let (lengths, offsets, matches) = (kept.lengths.as_ref()?, kept.offsets.as_ref()?, kept.matches.as_ref()?);
    let mut bits = Backward::new(from.rest())?;
    let mut length_at = lengths.start(&mut bits);
    let mut offset_at = offsets.start(&mut bits);
    let mut match_at = matches.start(&mut bits);
    let mut used = 0;
    for sequence in 1..=count {
        let wide = u32::from(offsets.cells[offset_at].symbol);
        let value = (1usize << wide) + bits.read(wide) as usize;
        let (base, wide) = match_length(matches.cells[match_at].symbol);
        let copied = (base + bits.read(wide)) as usize;
        let (base, wide) = literal_length(lengths.cells[length_at].symbol);
        let plain = (base + bits.read(wide)) as usize;
        if sequence != count {
            length_at = lengths.step(length_at, &mut bits);
            match_at = matches.step(match_at, &mut bits);
            offset_at = offsets.step(offset_at, &mut bits);
        }
        if bits.left < 0 {
            return None;
        }
        out.extend_from_slice(literals.get(used..used + plain)?);
        used += plain;
        let start = out.len().checked_sub(offset(value, plain == 0, &mut kept.back)?)?;
        if out.len() + copied > most {
            return None;
        }
        if start + copied <= out.len() {
            out.extend_from_within(start..start + copied);
        } else {
            for at in start..start + copied {
                out.push(out[at]);
            }
        }
    }
    out.extend_from_slice(&literals[used..]);
    (bits.left == 0 && out.len() <= most).then_some(())
}

pub(in crate::presentation::upscale) fn decompress(frame: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut from = Forward { data: frame, at: 0 };
    if from.number(4)? != u64::from(MAGIC) {
        return None;
    }
    let head = from.number(1)? as u8;
    let single = head & 0x20 != 0;
    if head & 0x0B != 0 {
        return None;
    }
    if !single {
        from.take(1)?;
    }
    let told = match (head >> 6, single) {
        (0, false) => None,
        (0, true) => Some(from.number(1)?),
        (1, _) => Some(from.number(2)? + 256),
        (2, _) => Some(from.number(4)?),
        _ => Some(from.number(8)?),
    };
    if told.is_some_and(|told| told != size as u64) {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    let mut kept = Kept { back: [1, 4, 8], ..Kept::default() };
    loop {
        let head = from.number(3)? as usize;
        let (last, kind, count) = (head & 1 != 0, head >> 1 & 3, head >> 3);
        match kind {
            0 => out.extend_from_slice(from.take(count)?),
            1 => {
                let byte = *from.take(1)?.first()?;
                if out.len() + count > size {
                    return None;
                }
                out.resize(out.len() + count, byte);
            }
            2 => block(from.take(count)?, &mut kept, &mut out, size)?,
            _ => return None,
        }
        if last {
            break;
        }
    }
    (out.len() == size).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: [u8; 311] = [
        0x28, 0xB5, 0x2F, 0xFD, 0x60, 0xCC, 0x06, 0x6D, 0x09, 0x00, 0x76, 0x9D, 0x3E, 0x17, 0xA0, 0xA9, 0xD2, 0x01, 0x80, 0x51,
        0xDA, 0x5C, 0x7D, 0x71, 0xF5, 0x0F, 0xAF, 0x4C, 0x52, 0xCA, 0x94, 0x64, 0xF5, 0xE5, 0xBF, 0xAA, 0x01, 0x40, 0x00, 0x35,
        0x00, 0x34, 0x00, 0x15, 0xB5, 0x6C, 0x46, 0x42, 0x37, 0x26, 0x0A, 0x5E, 0x98, 0x3A, 0x66, 0x43, 0xD4, 0xE0, 0x5E, 0x7A,
        0x42, 0xA6, 0xBB, 0x40, 0x2F, 0xD7, 0x5C, 0xCA, 0xCC, 0xC2, 0xEF, 0x47, 0xE4, 0xC0, 0x49, 0x38, 0x59, 0x56, 0x13, 0xEB,
        0xFB, 0xBB, 0x21, 0x2F, 0x1E, 0x03, 0x60, 0x80, 0x80, 0x81, 0x00, 0x83, 0x25, 0x08, 0x80, 0xE0, 0xC0, 0x82, 0x1D, 0x14,
        0x30, 0x48, 0xB0, 0x83, 0x01, 0x0A, 0x02, 0x51, 0xAC, 0x2E, 0x88, 0x25, 0x31, 0xCA, 0x3C, 0xBA, 0x10, 0x1E, 0x4C, 0xEB,
        0x17, 0x23, 0x8B, 0xAA, 0xF0, 0x6E, 0xE2, 0xBF, 0x09, 0xC2, 0xA0, 0x3D, 0x8A, 0x63, 0x4D, 0x26, 0x73, 0xD3, 0x6C, 0x84,
        0xF1, 0x51, 0xD5, 0x8D, 0x55, 0x89, 0x43, 0xD6, 0x61, 0x05, 0x8E, 0xA1, 0x75, 0x27, 0x7F, 0xCD, 0x64, 0x28, 0x1C, 0x03,
        0x21, 0x44, 0xEF, 0x49, 0x11, 0x29, 0xC6, 0x68, 0xB1, 0x76, 0x5A, 0x02, 0x67, 0xB2, 0xD8, 0x55, 0xB8, 0xED, 0x7A, 0xA9,
        0x3B, 0xCA, 0x87, 0xB1, 0xA1, 0x21, 0xD7, 0x3A, 0x65, 0xE8, 0xE6, 0x24, 0xB4, 0x50, 0x64, 0xA0, 0x49, 0x20, 0xDA, 0x8B,
        0x90, 0x79, 0x17, 0xEA, 0x44, 0x0B, 0xBF, 0xFC, 0x15, 0x51, 0xF4, 0x93, 0x8B, 0x30, 0x61, 0xBA, 0xB0, 0xAB, 0x38, 0xF7,
        0xA6, 0x5D, 0xCA, 0x30, 0xF3, 0xD4, 0x85, 0x16, 0x88, 0x8D, 0xAE, 0xD2, 0xA8, 0x17, 0x9F, 0xE2, 0x68, 0x3B, 0x66, 0x51,
        0x39, 0x7D, 0xF4, 0x21, 0x69, 0x74, 0x2B, 0x78, 0xE1, 0x30, 0xAD, 0xCA, 0x29, 0xEF, 0xAF, 0xA0, 0x2F, 0x4E, 0xC3, 0x59,
        0xE9, 0x97, 0x2E, 0x42, 0xA8, 0x11, 0x9C, 0x00, 0xF9, 0xFD, 0x33, 0x90, 0x2D, 0x57, 0x03, 0x11, 0xFC, 0x3F, 0x82, 0xDE,
        0x01, 0x66, 0x49, 0x0E, 0x10, 0xE5, 0xBF, 0xD0, 0x50, 0x68, 0x03, 0x04, 0x20, 0x93, 0x30, 0x5D, 0xBA, 0xC2, 0x53, 0x40,
        0x44, 0x81, 0xF2, 0x67, 0x34, 0x00, 0x77, 0x87, 0x01, 0x90, 0x55,
    ];

    fn words() -> Vec<u8> {
        let mut x = 1u32;
        let mut text = String::new();
        for i in 0..200 {
            x = (x * 75 + 74) % 65537;
            text += &if i % 3 == 0 { "the same words again, ".to_owned() } else { format!("{} ", x % 997) };
        }
        text.into_bytes()
    }

    #[test]
    fn a_text_is_given_back_whole() {
        assert_eq!(decompress(&WORDS, words().len()), Some(words()));
        let padded = [&WORDS[..], &[0; 5]].concat();
        assert_eq!(decompress(&padded, words().len()), Some(words()), "what follows the last block is not read");
    }

    #[test]
    fn a_run_of_one_byte_and_bytes_kept_as_they_are_are_read() {
        let run = [0x28, 0xB5, 0x2F, 0xFD, 0x64, 0xA0, 0x0E, 0x4D, 0x00, 0x00, 0x10, 0x6E, 0x6E, 0x01, 0x00, 0x9B, 0xF7, 0x01, 0x16, 0xDF, 0x62, 0x8C, 0xB5];
        assert_eq!(decompress(&run, 4000), Some(vec![b'n'; 4000]));
        let plain = [0x28, 0xB5, 0x2F, 0xFD, 0x20, 5, 41, 0, 0, b'p', b'l', b'a', b'i', b'n'];
        assert_eq!(decompress(&plain, 5), Some(b"plain".to_vec()));
    }

    #[test]
    fn another_size_a_dictionary_or_a_cut_frame_is_refused() {
        let size = words().len();
        assert_eq!(decompress(&WORDS, size - 1), None);
        assert_eq!(decompress(&WORDS, size + 1), None);
        assert!((0..WORDS.len()).all(|cut| decompress(&WORDS[..cut], size).is_none()));
        for flag in [1, 2, 3, 8] {
            let mut other = WORDS;
            other[4] |= flag;
            assert_eq!(decompress(&other, size), None);
        }
    }

    #[test]
    fn a_damaged_frame_never_gives_more_than_it_should() {
        let size = words().len();
        for at in 0..WORDS.len() {
            for bit in 0..8 {
                let mut damaged = WORDS;
                damaged[at] ^= 1 << bit;
                assert!(decompress(&damaged, size).is_none_or(|out| out.len() == size));
            }
        }
    }
}
