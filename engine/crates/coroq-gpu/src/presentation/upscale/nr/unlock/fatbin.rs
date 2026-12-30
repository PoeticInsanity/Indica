// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::zstd;

const MAGIC: u32 = 0xBA55_ED50;
const CONTAINER: usize = 16;
const HEAD: usize = 64;
const TEXT: u16 = 1;
const MACHINE: u16 = 2;
const FORM: u16 = 0x0101;
const PACKED_TEXT: u64 = 0x8041;
const PLAIN_MACHINE: u64 = 0x41;
const FROM_GENERATION: u32 = 120;

const SIZE: usize = 8;
const PACKED_SIZE: usize = 16;
const FLAGS: usize = 40;
const WHOLE_SIZE: usize = 56;

fn number<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn half(data: &[u8], at: usize) -> Option<u16> {
    number(data, at).map(u16::from_le_bytes)
}

fn word(data: &[u8], at: usize) -> Option<u32> {
    number(data, at).map(u32::from_le_bytes)
}

fn long(data: &[u8], at: usize) -> Option<u64> {
    number(data, at).map(u64::from_le_bytes)
}

struct Entry<'a> {
    head: &'a [u8],
    body: &'a [u8],
}

impl<'a> Entry<'a> {
    fn first(data: &'a [u8], kind: u16) -> Option<(Self, &'a [u8])> {
        let head = data.get(..word(data, 4)? as usize).filter(|head| head.len() >= HEAD)?;
        let size = usize::try_from(long(head, SIZE)?).ok()?;
        let rest = &data[head.len()..];
        let known = half(head, 0)? == kind && half(head, 2)? == FORM && word(head, 28)? == FROM_GENERATION;
        (known && size <= rest.len()).then(|| (Self { head, body: &rest[..size] }, &rest[size..]))
    }
}

pub(super) fn text_of(module: &[u8]) -> Option<String> {
    let whole = word(module, 0)? == MAGIC
        && half(module, 4)? == 1
        && usize::from(half(module, 6)?) == CONTAINER
        && long(module, 8)? == (module.len() - CONTAINER) as u64;
    let (text, rest) = Entry::first(module.get(CONTAINER..).filter(|_| whole)?, TEXT)?;
    let (_, rest) = Entry::first(rest, MACHINE)?;
    if !rest.is_empty() || long(text.head, FLAGS)? != PACKED_TEXT {
        return None;
    }
    let packed = text.body.get(..word(text.head, PACKED_SIZE)? as usize)?;
    let mut bytes = zstd::decompress(packed, usize::try_from(long(text.head, WHOLE_SIZE)?).ok()?)?;
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    String::from_utf8(bytes).ok()
}

pub(in crate::presentation::upscale) fn wrap(machine: &[u8], generation: u32) -> Vec<u64> {
    let size = machine.len().next_multiple_of(8);
    let mut head = [0; HEAD];
    head[..2].copy_from_slice(&MACHINE.to_le_bytes());
    head[2..4].copy_from_slice(&FORM.to_le_bytes());
    head[4..8].copy_from_slice(&(HEAD as u32).to_le_bytes());
    head[SIZE..SIZE + 8].copy_from_slice(&(size as u64).to_le_bytes());
    head[24..26].copy_from_slice(&8u16.to_le_bytes());
    head[26..28].copy_from_slice(&1u16.to_le_bytes());
    head[28..32].copy_from_slice(&generation.to_le_bytes());
    head[FLAGS..FLAGS + 8].copy_from_slice(&PLAIN_MACHINE.to_le_bytes());
    let mut bytes = Vec::with_capacity(CONTAINER + HEAD + size);
    bytes.extend_from_slice(&MAGIC.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&(CONTAINER as u16).to_le_bytes());
    bytes.extend_from_slice(&((HEAD + size) as u64).to_le_bytes());
    bytes.extend_from_slice(&head);
    bytes.extend_from_slice(machine);
    bytes.resize(CONTAINER + HEAD + size, 0);
    bytes.chunks_exact(8).map(|eight| u64::from_le_bytes(eight.try_into().unwrap_or_default())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = ".version 9.4\n.target sm_120\n";

    fn frame(text: &str) -> Vec<u8> {
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0x20, text.len() as u8];
        frame.extend_from_slice(&(((text.len() as u32) << 3) | 1).to_le_bytes()[..3]);
        frame.extend_from_slice(text.as_bytes());
        frame
    }

    fn entry(kind: u16, head: usize, flags: u64, body: &[u8], packed: usize, whole: usize) -> Vec<u8> {
        let mut entry = vec![0xAB; head];
        entry[..2].copy_from_slice(&kind.to_le_bytes());
        entry[2..4].copy_from_slice(&FORM.to_le_bytes());
        entry[4..8].copy_from_slice(&(head as u32).to_le_bytes());
        entry[28..32].copy_from_slice(&FROM_GENERATION.to_le_bytes());
        entry[SIZE..SIZE + 8].copy_from_slice(&(body.len() as u64).to_le_bytes());
        entry[PACKED_SIZE..PACKED_SIZE + 4].copy_from_slice(&(packed as u32).to_le_bytes());
        entry[FLAGS..FLAGS + 8].copy_from_slice(&flags.to_le_bytes());
        entry[WHOLE_SIZE..WHOLE_SIZE + 8].copy_from_slice(&(whole as u64).to_le_bytes());
        entry.extend_from_slice(body);
        entry
    }

    fn container(entries: &[Vec<u8>]) -> Vec<u8> {
        let body = entries.concat();
        let mut module = MAGIC.to_le_bytes().to_vec();
        module.extend_from_slice(&1u16.to_le_bytes());
        module.extend_from_slice(&(CONTAINER as u16).to_le_bytes());
        module.extend_from_slice(&(body.len() as u64).to_le_bytes());
        module.extend_from_slice(&body);
        module
    }

    fn shipped(text: &str) -> [Vec<u8>; 2] {
        let packed = frame(&format!("{text}\0"));
        let mut body = packed.clone();
        body.resize(packed.len().next_multiple_of(8), 0);
        [
            entry(TEXT, 96, PACKED_TEXT, &body, packed.len(), text.len() + 1),
            entry(MACHINE, 120, 0x100_8041, &[7; 24], 21, 640),
        ]
    }

    fn bytes(words: &[u64]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_le_bytes()).collect()
    }

    #[test]
    fn the_text_is_read_from_a_shipped_module() {
        assert_eq!(text_of(&container(&shipped(SAID))).as_deref(), Some(SAID));
    }

    #[test]
    fn a_module_for_a_card_holds_its_code_alone() {
        for generation in [89, FROM_GENERATION] {
            let made = bytes(&wrap(&[1, 2, 3, 4, 5], generation));
            assert_eq!(made.len(), CONTAINER + HEAD + 8);
            assert_eq!(long(&made, 8), Some((HEAD + 8) as u64));
            let head = &made[CONTAINER..];
            assert_eq!((half(head, 0), half(head, 2), word(head, 4)), (Some(MACHINE), Some(FORM), Some(HEAD as u32)));
            assert_eq!((long(head, SIZE), word(head, 28), long(head, FLAGS)), (Some(8), Some(generation), Some(0x41)));
            assert_eq!(&head[HEAD..], [1, 2, 3, 4, 5, 0, 0, 0]);
        }
    }

    #[test]
    fn a_module_that_is_not_as_expected_is_refused() {
        let module = container(&shipped(SAID));
        for (at, value) in [(0, 0), (4, 2), (6, 24), (8, 1), (CONTAINER, 2), (CONTAINER + 2, 0), (CONTAINER + 28, 119)] {
            let mut other = module.clone();
            other[at] = value;
            assert!(text_of(&other).is_none(), "{at}");
        }
        let [text, machine] = shipped(SAID);
        let plain = entry(TEXT, 96, 0x41, &[0x20; 24], 0, 0);
        for entries in [
            vec![text.clone()],
            vec![machine.clone(), text.clone()],
            vec![text.clone(), machine.clone(), machine.clone()],
            vec![plain, machine],
        ] {
            assert!(text_of(&container(&entries)).is_none());
        }
        assert!((0..module.len()).all(|len| text_of(&module[..len]).is_none()));
    }
}
