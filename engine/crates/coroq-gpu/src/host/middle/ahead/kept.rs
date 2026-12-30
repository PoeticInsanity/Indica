// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::diag::turns::Turns;
use crate::host::FastMap;
use crate::presentation::between::Lent;
use crate::presentation::between::room::{self, Room, len_of};
use crate::presentation::middle_image;

pub(super) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_READ_ONCE";
const LARGE: usize = if cfg!(test) { 4 } else { 4 << 10 };

static AGAIN: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static LENT: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static PLACED: [[AtomicU64; 3]; 2] = [const { [const { AtomicU64::new(0) }; 3] }; 2];
static READING: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub(super) struct Kept {
    on: bool,
    lends: bool,
    reads: Vec<[usize; 2]>,
    asked: Vec<(u64, usize)>,
    bytes: Vec<u8>,
    rooms: Vec<(Vec<(u64, usize)>, Lent)>,
    large: FastMap<(u64, usize), (usize, usize)>,
    known: usize,
    next: usize,
    reading: Duration,
}

impl Kept {
    pub(super) fn wanted() -> Kept {
        static TURNS: Turns = Turns::of(SWITCH);
        static ASKED: OnceLock<bool> = OnceLock::new();
        let on = *ASKED.get_or_init(|| middle_image::brings(SWITCH)) && TURNS.on();
        Kept { on, lends: on && room::nothing_twice(), ..Kept::default() }
    }

    pub(super) fn again(self) -> Kept {
        AGAIN[0].fetch_add(u64::from(self.on), Relaxed);
        let known = if self.lends { self.rooms.len() } else { self.reads.len() };
        Kept { known, next: 0, large: FastMap::default(), ..self }
    }

    pub(super) fn lends(&self) -> bool {
        self.lends
    }

    fn keeps(&mut self, asked: &[(u64, usize)], room: Lent) {
        let mut from = 0;
        for &(at, len) in asked {
            if len >= LARGE {
                self.large.insert((at, len), (self.rooms.len(), from));
            }
            from += len;
        }
        AGAIN[2].fetch_add(if self.known == 0 { 0 } else { from as u64 }, Relaxed);
        self.rooms.push((asked.to_vec(), room));
    }

    fn known(&mut self, asked: &[(u64, usize)]) -> Option<Lent> {
        let n = (0..self.known).map(|n| (self.next + n) % self.known).find(|&n| self.rooms[n].0 == asked)?;
        self.next = n + 1;
        AGAIN[1].fetch_add(self.rooms[n].1.len() as u64, Relaxed);
        Some(self.rooms[n].1.clone())
    }

    fn fills(&mut self, asked: &[(u64, usize)], mut to: &mut [u8], mut read: impl FnMut(&[(u64, usize)], &mut [u8]) -> bool) -> bool {
        let of_a_large = |piece: &(u64, usize)| if piece.1 >= LARGE { self.large.get(piece).copied() } else { None };
        let (mut left, mut reading) = (asked, self.reading);
        while let Some(first) = left.first() {
            let known = of_a_large(first);
            let many = if known.is_some() { 1 } else { left.iter().take_while(|piece| of_a_large(piece).is_none()).count() };
            let (these, rest) = left.split_at(many);
            let (part, after) = std::mem::take(&mut to).split_at_mut(len_of(these));
            if let Some((n, from)) = known {
                part.copy_from_slice(&self.rooms[n].1[from..from + part.len()]);
                LENT[2].fetch_add(part.len() as u64, Relaxed);
            } else {
                let since = Instant::now();
                let read = read(these, part);
                reading += since.elapsed();
                if !read {
                    return false;
                }
            }
            (left, to) = (rest, after);
        }
        self.reading = reading;
        true
    }

    pub(super) fn bytes(&mut self, asked: &[(u64, usize)], read: impl FnMut(&[(u64, usize)], &mut [u8]) -> bool) -> Option<Lent> {
        if let Some(known) = self.known(asked) {
            return Some(known);
        }
        let mut room = Room::of(len_of(asked));
        if !self.fills(asked, &mut room, read) {
            return None;
        }
        LENT[0].fetch_add(1, Relaxed);
        LENT[1].fetch_add(room.len() as u64, Relaxed);
        let room = Lent::new(room);
        self.keeps(asked, room.clone());
        Some(room)
    }

    fn read(&self, n: usize) -> (&[(u64, usize)], &[u8]) {
        let from = |n: usize| self.reads.get(n).copied().unwrap_or([self.asked.len(), self.bytes.len()]);
        let ([asked, bytes], [asked_to, bytes_to]) = (from(n), from(n + 1));
        (&self.asked[asked..asked_to], &self.bytes[bytes..bytes_to])
    }

    pub(super) fn reads(&mut self, asked: &[(u64, usize)], to: &mut [u8], mut read: impl FnMut(&[(u64, usize)], &mut [u8]) -> bool) -> bool {
        if self.lends {
            let len = len_of(asked);
            if let Some(known) = self.known(asked) {
                to[..len].copy_from_slice(&known);
                return true;
            }
            let read = self.fills(asked, &mut to[..len], read);
            if read {
                let mut room = Room::of(len);
                room.copy_from_slice(&to[..len]);
                self.keeps(asked, Lent::new(room));
            }
            return read;
        }
        let known = (0..self.known).map(|n| (self.next + n) % self.known).find(|&n| self.read(n).0 == asked);
        if let Some(n) = known {
            let bytes = self.read(n).1;
            to[..bytes.len()].copy_from_slice(bytes);
            AGAIN[1].fetch_add(bytes.len() as u64, Relaxed);
            self.next = n + 1;
            return true;
        }
        let since = Instant::now();
        let read = read(asked, to);
        self.reading += since.elapsed();
        if read && self.on {
            let len = len_of(asked);
            self.reads.push([self.asked.len(), self.bytes.len()]);
            self.asked.extend_from_slice(asked);
            self.bytes.extend_from_slice(&to[..len]);
            AGAIN[2].fetch_add(if self.known == 0 { 0 } else { len as u64 }, Relaxed);
        }
        read
    }

    pub(super) fn count(&self, places: u64, took: u64) {
        READING.fetch_add(self.reading.as_micros() as u64, Relaxed);
        PLACED[usize::from(self.lends)].iter().zip([1, places, took]).for_each(|(sum, more)| _ = sum.fetch_add(more, Relaxed));
    }
}

fn placed(how: &str, [images, places, took]: [u64; 3]) -> String {
    let each = |sum: u64| sum as f64 / images.max(1) as f64;
    format!("{:.2} ms an image {how} it for {:.0} places, {images} times", each(took) / 1e3, each(places))
}

pub(super) fn taken(images: u64) -> String {
    let reading = READING.swap(0, Relaxed) as f64 / images.max(1) as f64 / 1e3;
    let again = match AGAIN.each_ref().map(|count| count.swap(0, Relaxed)) {
        [0, ..] => String::new(),
        [images, given, read] => {
            let kb = |bytes: u64| bytes as f64 / images as f64 / 1024.0;
            format!(
                "; {images} placed a second time from the {:.1} KB the first time had read, {:.1} KB read for it alone ({SWITCH})",
                kb(given),
                kb(read)
            )
        }
    };
    let (made, [without, with]) = (room::new_taken(), PLACED.each_ref().map(|sums| sums.each_ref().map(|sum| sum.swap(0, Relaxed))));
    let lent = match LENT.each_ref().map(|count| count.swap(0, Relaxed)) {
        [0, ..] => String::new(),
        [times, lent, twice] => {
            let each = |count: u64| count as f64 / with[0].max(1) as f64;
            format!(
                "; {:.1} KB an image lent where they were read, {:.1} times, {:.1} KB of them in new memory, {:.1} KB more read once \
                 for two, placed in {} and {} ({})",
                each(lent) / 1024.0,
                each(times),
                each(made) / 1024.0,
                each(twice) / 1024.0,
                placed("with", with),
                placed("without", without),
                room::SWITCH
            )
        }
    };
    format!("; {reading:.2} ms an image to read what moves{again}{lent}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_by(kept: &mut Kept, asked: &[(u64, usize)], from: u8) -> (Vec<u8>, bool) {
        let mut to = vec![0; asked.iter().map(|(_, len)| len).sum()];
        let mut read = false;
        assert!(kept.reads(asked, &mut to, |_, to| {
            read = true;
            to.iter_mut().zip(from..).for_each(|(to, n)| *to = n);
            true
        }));
        (to, read)
    }

    const FIRST: &[(u64, usize)] = &[(0x100, 3), (0x200, 2)];
    const SECOND: &[(u64, usize)] = &[(0x300, 4)];
    const THIRD: &[(u64, usize)] = &[(0x300, 2)];

    #[test]
    fn what_was_read_for_the_first_place_is_not_read_again_for_the_second() {
        let mut kept = Kept { on: true, ..Kept::default() };
        assert_eq!(read_by(&mut kept, FIRST, 1), (vec![1, 2, 3, 4, 5], true));
        assert_eq!(read_by(&mut kept, SECOND, 11), (vec![11, 12, 13, 14], true));
        assert_eq!(read_by(&mut kept, SECOND, 21), (vec![21, 22, 23, 24], true), "the first time reads all it asks for");
        let mut kept = kept.again();
        assert_eq!(read_by(&mut kept, FIRST, 91), (vec![1, 2, 3, 4, 5], false));
        assert_eq!(read_by(&mut kept, THIRD, 91), (vec![91, 92], true), "a part of a block is not the block");
        assert_eq!(read_by(&mut kept, SECOND, 91), (vec![11, 12, 13, 14], false));
        assert_eq!(read_by(&mut kept, FIRST, 91), (vec![1, 2, 3, 4, 5], false), "in another order");
        let mut kept = kept.again();
        assert_eq!(read_by(&mut kept, THIRD, 71), (vec![91, 92], false), "what the second place alone read, for a third");
    }

    #[test]
    fn nothing_is_kept_unless_asked_for_nor_of_a_read_that_failed() {
        let mut kept = Kept::default();
        read_by(&mut kept, FIRST, 1);
        assert_eq!(read_by(&mut kept.again(), FIRST, 91), (vec![91, 92, 93, 94, 95], true));
        let mut kept = Kept { on: true, ..Kept::default() };
        assert!(!kept.reads(FIRST, &mut [0; 5], |_, _| false));
        assert_eq!(read_by(&mut kept.again(), FIRST, 91), (vec![91, 92, 93, 94, 95], true));
    }

    #[derive(Default)]
    struct Card {
        given: u8,
        asked: Vec<(u64, usize)>,
    }

    impl Card {
        fn read(&mut self, asked: &[(u64, usize)], to: &mut [u8]) -> bool {
            self.asked.extend_from_slice(asked);
            self.given += 1;
            to.fill(self.given);
            true
        }

        fn lends(&mut self, kept: &mut Kept, asked: &[(u64, usize)]) -> (Vec<u8>, Vec<(u64, usize)>) {
            let lent = kept.bytes(asked, |asked, to| self.read(asked, to)).expect("it is read");
            (lent.to_vec(), std::mem::take(&mut self.asked))
        }
    }

    #[test]
    fn a_large_piece_read_with_others_is_given_again_and_the_rest_is_read() {
        let (mut card, mut kept) = (Card::default(), Kept { on: true, lends: true, ..Kept::default() });
        let first = [(0x100, 4), (0x200, 2), (0x300, 6)];
        assert_eq!(card.lends(&mut kept, &first), (vec![1; 12], first.to_vec()));
        let others = [(0x900, 1), (0x910, 5), (0x300, 6), (0x100, 4), (0x200, 2), (0x100, 5)];
        let (bytes, read) = card.lends(&mut kept, &others);
        assert_eq!(bytes, [vec![2; 6], vec![1; 10], vec![3; 7]].concat(), "a short piece is read again, so is one of another length");
        assert_eq!(read, [others[0], others[1], others[4], others[5]]);
        let mut to = [0; 10];
        assert!(kept.reads(&others[2..4], &mut to, |asked, to| card.read(asked, to)) && card.asked.is_empty());
        assert_eq!(to, [1; 10], "whoever has a place of its own for them has them too");
        let mut kept = kept.again();
        assert_eq!(card.lends(&mut kept, &others), (bytes, Vec::new()));
        assert_eq!(card.lends(&mut kept, &first), (vec![1; 12], Vec::new()), "in another order");
        assert!(kept.reads(&others[2..4], &mut to, |_, _| false), "known as a whole");
        let apart = [(0x300, 6), (0x920, 5)];
        assert_eq!(card.lends(&mut kept, &apart), (vec![4; 11], apart.to_vec()), "what is asked otherwise is all of one time");
        assert!(kept.bytes(&[(0x400, 1)], |_, _| false).is_none());
    }
}
