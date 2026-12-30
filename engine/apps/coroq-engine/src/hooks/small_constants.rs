// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use super::asset_requests::on;
use super::title_has;
use super::trees::read_into;

mod full;
mod size;

pub(crate) use size::grow;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const EVERY: Duration = Duration::from_secs(1);
const UNIT: usize = 16;

const MAP: usize = 0x760_E170;
const READY: usize = 0x760_E1E0;

const TAKE: usize = 0xF_9F00;
const COUNTS_UNITS: usize = 0xF_9F0A;
const COUNTS_UNITS_BYTES: [u8; 15] =
    [0x44, 0x8B, 0x0D, 0x6B, 0x42, 0x51, 0x07, 0x48, 0x83, 0xC2, 0x0F, 0x48, 0xC1, 0xEA, 0x04];
const READS_MAP: usize = 0xF_9F21;
const READS_MAP_BYTES: [u8; 14] = [0x44, 0x8B, 0x1D, 0x50, 0x42, 0x51, 0x07, 0x4C, 0x8B, 0x15, 0x41, 0x42, 0x51, 0x07];
const SAYS_READY: usize = 0x5AC_F0E9;
const SAYS_READY_BYTES: [u8; 7] = [0xC6, 0x05, 0xF0, 0xF0, 0xB3, 0x01, 0x01];

static USED: AtomicU32 = AtomicU32::new(0);
static KILOBYTES: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Room {
    free: usize,
    longest: usize,
}

pub(crate) fn percent_used() -> u32 {
    USED.load(Ordering::Relaxed)
}

pub(crate) fn text() -> String {
    let [used, most, all] = KILOBYTES.each_ref().map(|kb| kb.load(Ordering::Relaxed));
    format!("{used}/{most}/{all} KB")
}

fn percent(now: Room, units: usize, refused: bool) -> u32 {
    if refused { 100 } else { (100 * (units - now.free) / units) as u32 }
}

fn room(map: &[u8], units: usize) -> Room {
    let (mut room, mut run) = (Room::default(), 0);
    for (k, word) in map.chunks_exact(4).enumerate() {
        let word = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
        let inside = units.saturating_sub(32 * k).min(32);
        let mut bit = 0;
        while bit < inside {
            let rest = word >> bit;
            let free = rest & 1 == 1;
            let same = if free { rest.trailing_ones() } else { rest.trailing_zeros() };
            let same = (same as usize).min(inside - bit);
            run = if free { run + same } else { 0 };
            room.free += if free { same } else { 0 };
            room.longest = room.longest.max(run);
            bit += same;
        }
    }
    room
}

fn read(base: usize, map: &mut Vec<u8>) -> Option<(Room, usize)> {
    let (mut ready, mut head) = ([0; 1], [0; 16]);
    if !read_into(base + READY, &mut ready) || ready != [1] || !read_into(base + MAP, &mut head) {
        return None;
    }
    let first = usize::from_le_bytes(head[..8].try_into().ok()?);
    let units = u32::from_le_bytes(head[12..].try_into().ok()?) as usize;
    map.resize(4 * units.div_ceil(32), 0);
    (units != 0 && read_into(first, map)).then(|| (room(map, units), units))
}

struct Told {
    free: u32,
    longest: u32,
}

impl Told {
    const NOTHING: Self = Told { free: u32::MAX, longest: u32::MAX };

    fn halved(&mut self, now: Room) -> bool {
        let level = |units: usize| usize::BITS - units.leading_zeros();
        let (free, longest) = (level(now.free), level(now.longest));
        let less = free < self.free || longest < self.longest;
        *self = Told { free: self.free.min(free), longest: self.longest.min(longest) };
        less
    }
}

fn watch(base: usize, set_aside: bool) {
    let then = if set_aside { "goes behind it, where others may take its place" } else { "is written outside it" };
    let (mut map, mut told, mut refused) = (Vec::new(), Told::NOTHING, 0);
    loop {
        std::thread::sleep(EVERY);
        let before = std::mem::replace(&mut refused, full::refused());
        let Some((now, units)) = read(base, &mut map) else { continue };
        let percent = percent(now, units, refused > before);
        full::filled(percent);
        USED.store(percent, Ordering::Relaxed);
        let [used, all] = [units - now.free, units].map(|n| (n * UNIT >> 10) as u32);
        KILOBYTES[0].store(used, Ordering::Relaxed);
        KILOBYTES[1].fetch_max(used, Ordering::Relaxed);
        KILOBYTES[2].store(all, Ordering::Relaxed);
        if refused.checked_ilog2() > before.checked_ilog2() {
            tracing::warn!(
                "small constants: {refused} blocks have found no room in the title's heap and went behind it, where they take \
                 the place of older ones: some colours may be wrong (said again each time this number doubles)"
            );
        }
        if !told.halved(now) {
            continue;
        }
        let [free, size, longest] = [now.free, units, now.longest].map(|n| n * UNIT >> 10);
        if now.free < units / 16 {
            tracing::warn!(
                "small constants: {free} KB free of the {size} KB in the title's heap, {longest} KB of them in one piece, the \
                 least so far; a block that finds no room there {then} (title+{TAKE:#x})"
            );
        } else {
            tracing::info!(
                "small constants: {free} KB free of the {size} KB in the title's heap, {longest} KB of them in one piece, the \
                 least so far"
            );
        }
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::debug!("small constants: the title's heap is not known in this build and is not read");
        return;
    }
    let known: [(usize, &[u8]); 3] = [
        (COUNTS_UNITS, &COUNTS_UNITS_BYTES),
        (READS_MAP, &READS_MAP_BYTES),
        (SAYS_READY, &SAYS_READY_BYTES),
    ];
    if let Err(e) = unsafe { title_has(base, &known) } {
        tracing::warn!("small constants: the title's heap is not read: {e}");
        return;
    }
    size::install(base);
    let set_aside = on(std::env::var("COROQ_SMALL_CONSTANTS_FULL").ok().as_deref()) && full::install(base);
    let spawned = std::thread::Builder::new().name("coroq-small-constants".into()).spawn(move || watch(base, set_aside));
    if let Err(e) = spawned {
        tracing::warn!("small constants: no thread to read the title's heap: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image::{self, aims_at};
    use super::*;

    fn map(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_le_bytes()).collect()
    }

    #[test]
    fn free_units_and_their_longest_run_are_counted_up_to_the_last_unit() {
        for (words, units, free, longest) in [
            (&[u32::MAX, u32::MAX][..], 64, 64, 64),
            (&[u32::MAX, u32::MAX], 40, 40, 40),
            (&[u32::MAX, u32::MAX], 32, 32, 32),
            (&[0, 0], 64, 0, 0),
            (&[0xF000_0000, 0x0000_000F], 64, 8, 8),
            (&[0x0000_0F0F, 0x8000_0001], 64, 10, 4),
            (&[0x0000_0F0F, 0x8000_0001], 63, 9, 4),
            (&[0xFFFF_FFFE, 0x7FFF_FFFF], 64, 62, 62),
            (&[], 0, 0, 0),
        ] {
            assert_eq!(room(&map(words), units), Room { free, longest }, "{words:x?} {units}");
        }
    }

    #[test]
    fn only_the_first_reading_and_each_halving_are_told() {
        let mut told = Told::NOTHING;
        for (free, longest, says) in [
            (1000, 900, true),
            (990, 900, false),
            (600, 513, false),
            (600, 511, true),
            (700, 800, false),
            (511, 300, true),
            (300, 256, false),
            (1, 1, true),
            (0, 0, true),
            (0, 0, false),
            (1000, 900, false),
        ] {
            assert_eq!(told.halved(Room { free, longest }), says, "{free} {longest}");
        }
    }

    #[test]
    fn the_heap_counts_as_full_while_blocks_find_no_room_in_it() {
        for (free, expected) in [(1000, 0), (999, 0), (350, 65), (100, 90), (0, 100)] {
            assert_eq!(percent(Room { free, longest: 1 }, 1000, false), expected, "{free}");
            assert_eq!(percent(Room { free, longest: 1 }, 1000, true), 100);
        }
    }

    #[test]
    fn a_heap_not_made_yet_or_let_go_is_not_read() {
        let page = MAP & !0xFFF;
        let base = title_image::with_pages(page + 0x1000, &[page..page + 0x1000]);
        let words = map(&[0x0000_FFFF, 0, u32::MAX]);
        let mut into = Vec::new();
        let write = |rva: usize, bytes: &[u8]| title_image::write(base + rva, bytes);
        write(MAP, &(words.as_ptr() as usize).to_le_bytes());
        write(MAP + 8, &3u32.to_le_bytes());
        write(MAP + 12, &80u32.to_le_bytes());
        assert_eq!(read(base, &mut into), None);
        write(READY, &[1]);
        assert_eq!(read(base, &mut into), Some((Room { free: 32, longest: 16 }, 80)));
        for gone in [0, base] {
            write(MAP, &gone.to_le_bytes());
            assert_eq!(read(base, &mut into), None);
        }
        write(MAP, &(words.as_ptr() as usize).to_le_bytes());
        write(MAP + 12, &0u32.to_le_bytes());
        assert_eq!(read(base, &mut into), None);
    }

    #[test]
    fn the_heap_is_read_where_the_title_s_own_take_reads_it() {
        assert_eq!(aims_at(COUNTS_UNITS, &COUNTS_UNITS_BYTES, 3, 0), MAP + 12);
        assert_eq!(1 << COUNTS_UNITS_BYTES[14], UNIT);
        assert_eq!(usize::from(COUNTS_UNITS_BYTES[10]), UNIT - 1);
        assert_eq!(aims_at(READS_MAP, &READS_MAP_BYTES, 3, 0), MAP + 8);
        assert_eq!(aims_at(READS_MAP, &READS_MAP_BYTES, 10, 0), MAP);
        assert_eq!(aims_at(SAYS_READY, &SAYS_READY_BYTES, 2, 1), READY);
        assert!((TAKE..TAKE + 0x1B0).contains(&COUNTS_UNITS));
        for (rva, bytes) in
            [(COUNTS_UNITS, &COUNTS_UNITS_BYTES[..]), (READS_MAP, &READS_MAP_BYTES), (SAYS_READY, &SAYS_READY_BYTES)]
        {
            title_image::assert_holds(rva, bytes);
        }
        assert_eq!(title_image::BUILD, IMAGE);
    }
}
