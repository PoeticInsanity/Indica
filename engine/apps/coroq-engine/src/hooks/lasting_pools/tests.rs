// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const CARD: usize = 0x1F4_5678_0080;
const DATA: usize = 0x3C70_0080;
const LINKS: usize = 0x2_4321_0080;
const LEN: usize = 0x4_0000;
const LAST: u32 = 0x1_FFFF;

fn pools() -> LastingPools {
    let events = coroq_game::hooks::find_build_hooks("b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93");
    events.and_then(|hooks| hooks.heap_events.as_ref()).expect("the build's hooks").lasting
}

fn on_card(address: usize) -> usize {
    if (DATA..DATA + LEN).contains(&address) { address - DATA + CARD } else { address }
}

fn links(address: usize) -> usize {
    if (DATA..DATA + LEN).contains(&address) { address - DATA + LINKS } else { address }
}

struct Title {
    image: Vec<u8>,
    records: Vec<[u64; 6]>,
}

impl Title {
    fn new(pools: &LastingPools, laid: &[Items], beside: &[(usize, usize)]) -> Title {
        let record =
            |items: &Items| [0x77, items.at as u64, items.at as u64, 0, items.size as u64 | (items.count as u64) << 32, 0x55];
        let mut title = Title {
            image: vec![0u8; pools.records.max(pools.beside) + 8 * pools.kinds],
            records: laid.iter().map(record).collect(),
        };
        for kind in 0..laid.len() {
            let record = title.records[kind].as_ptr() as usize;
            title.put(pools.records + 8 * kind, record);
        }
        beside.iter().for_each(|&(kind, at)| title.put(pools.beside + 8 * kind, at));
        title
    }

    fn put(&mut self, at: usize, value: usize) {
        self.image[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }

    fn get(&self, at: usize) -> usize {
        usize::from_le_bytes(self.image[at..at + 8].try_into().expect("eight bytes"))
    }
}

#[test]
fn the_items_move_to_the_card_and_the_lists_of_free_ones_to_memory_of_their_own() {
    let pools = pools();
    let laid = [
        Items { at: DATA, size: 8, count: 24 },
        Items { at: DATA + 0x100, size: 96, count: 10 },
        Items { at: DATA + 0x800, size: 1580, count: 5 },
    ];
    let beside = [(1, DATA + 0x500), (2, 0), (5, 0x9000_0000)];
    let title = Title::new(&pools, &laid, &beside);
    let image = title.image.as_ptr() as usize;
    let mut told = Vec::new();
    let refused = |at: usize, len: usize, items: &[Items], used: &[usize]| {
        told.push((at, len, items.to_vec(), used.to_vec()));
        false
    };
    unsafe { handed_over(&pools, image, (DATA, LEN), refused, [on_card, links]) };
    assert_eq!(told, [(DATA, LEN, laid.to_vec(), vec![0x77; laid.len()])]);
    let as_made = Title::new(&pools, &laid, &beside);
    assert_eq!(title.records, as_made.records, "refused: nothing moves");
    assert_eq!(title.get(pools.beside + 8), DATA + 0x500);
    unsafe { handed_over(&pools, image, (DATA, LEN), |_, _, _, _| true, [on_card, links]) };
    for (record, items) in title.records.iter().zip(&laid) {
        assert_eq!(record[1] as usize, on_card(items.at), "where the card reads them and the title writes them");
        assert_eq!(record[2] as usize, links(items.at), "where the title keeps the number of the next free one");
        let rest = [0, 3, 4, 5].map(|k| record[k]);
        assert_eq!(rest, [0x77, 0, items.size as u64 | (items.count as u64) << 32, 0x55]);
    }
    let there = [0, 1, 2, 5].map(|kind| title.get(pools.beside + 8 * kind));
    assert_eq!(there, [0, on_card(DATA + 0x500), 0, 0x9000_0000], "only what lies in the data moves");
    unsafe { handed_over(&pools, image, (0, LEN), |_, _, _, _| panic!("there are no data yet"), [on_card, links]) };
}

#[repr(C)]
struct Record {
    used: usize,
    items: usize,
    links: usize,
    head: u64,
    size: u32,
    count: u32,
}

fn taken(record: &mut Record, used: &mut [u8]) -> Option<usize> {
    let index = (record.head & u64::from(LAST)) as u32;
    if index == LAST {
        return None;
    }
    let at = record.links + (index * record.size) as usize;
    record.head = u64::from(unsafe { get::<u32>(at) } & LAST);
    used[index as usize] |= 1;
    Some(at)
}

fn given_back(record: &mut Record, used: &mut [u8], index: u32) {
    assert_eq!(used[index as usize] & 1, 1);
    used[index as usize] &= !1;
    unsafe { put(record.links + (index * record.size) as usize, (record.head & u64::from(LAST)) as u32) };
    record.head = u64::from(index);
}

#[test]
fn items_are_taken_and_given_back_without_a_read_of_the_card() {
    const SIZE: usize = 20;
    const COUNT: usize = 50;
    let (mut title, mut card) = (vec![0u32; SIZE * COUNT / 4], vec![0xEEEE_EEEEu32; SIZE * COUNT / 4]);
    for (item, words) in title.chunks_mut(SIZE / 4).enumerate() {
        words[0] = if item + 1 < COUNT { item as u32 + 1 } else { LAST };
    }
    let (at, on_card) = (title.as_ptr() as usize, card.as_ptr() as usize);
    let mut used = vec![0u8; COUNT];
    let mut record =
        Record { used: used.as_ptr() as usize, items: on_card, links: at, head: 0, size: SIZE as u32, count: COUNT as u32 };
    let mut held: Vec<(u32, u32)> = Vec::new();
    let mut seed = 1u32;
    for turn in 0..2000u32 {
        seed = seed.wrapping_mul(0x9E37_79B9).wrapping_add(turn);
        if seed >> 31 == 0 || held.is_empty() {
            let Some(there) = taken(&mut record, &mut used) else { continue };
            let index = ((there - at) / SIZE) as u32;
            let words = (there - at + on_card) as *mut u32;
            (0..SIZE / 4).for_each(|k| unsafe { words.add(k).write(turn + k as u32) });
            assert!(held.iter().all(|&(other, _)| other != index), "taken twice");
            held.push((index, turn));
        } else {
            let (index, turn) = held.swap_remove(seed as usize % held.len());
            let words = &card[index as usize * SIZE / 4..][..SIZE / 4];
            assert!(words.iter().enumerate().all(|(k, &word)| word == turn + k as u32), "item {index} as it was written");
            given_back(&mut record, &mut used, index);
        }
    }
    assert!(!held.is_empty());
    card.clear();
    assert_eq!((record.items, record.count, record.used), (on_card, COUNT as u32, used.as_ptr() as usize));
}
