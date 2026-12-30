// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::{Deref, DerefMut, Range};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use super::Image;
use crate::diag::turns::Turns;
use crate::presentation::middle_image;

pub(crate) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_NOTHING_TWICE";

const LEAST: usize = if cfg!(test) { 64 } else { 64 << 10 };
const MOST_SPARE: usize = 8;
const TOO_LARGE: usize = 8;

static SPARE: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
static NEW: AtomicU64 = AtomicU64::new(0);

pub(crate) type Lent = Arc<Room>;

#[derive(Default)]
pub(crate) struct Room {
    bytes: Vec<u8>,
    len: usize,
    goes_back: bool,
}

#[cfg(test)]
thread_local! {
    static FOR_TEST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn nothing_twice_for_test<T>(on: bool, works: impl FnOnce() -> T) -> T {
    let before = FOR_TEST.replace(Some(on));
    let made = works();
    FOR_TEST.set(before);
    made
}

pub(crate) fn nothing_twice() -> bool {
    #[cfg(test)]
    if let Some(on) = FOR_TEST.get() {
        return on;
    }
    static TURNS: Turns = Turns::of(SWITCH);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| middle_image::brings(SWITCH)) && TURNS.on()
}

fn spare() -> MutexGuard<'static, Vec<Vec<u8>>> {
    SPARE.lock().unwrap_or_else(|e| e.into_inner())
}

fn fitting(spare: &mut Vec<Vec<u8>>, len: usize) -> Option<Vec<u8>> {
    let fits = |bytes: &Vec<u8>| (len..=len.saturating_mul(TOO_LARGE)).contains(&bytes.len());
    let fitting = spare.iter().enumerate().filter(|(_, bytes)| fits(bytes)).min_by_key(|(_, bytes)| bytes.len());
    fitting.map(|(n, _)| n).map(|n| spare.swap_remove(n))
}

impl Room {
    pub(crate) fn of(len: usize) -> Room {
        if len < LEAST || !nothing_twice() {
            return Room { bytes: vec![0; len], len, goes_back: false };
        }
        Room::kept_from_before(len)
    }

    fn kept_from_before(len: usize) -> Room {
        let known = fitting(&mut spare(), len);
        let new = || {
            NEW.fetch_add(len as u64, Relaxed);
            vec![0; len.next_power_of_two()]
        };
        Room { bytes: known.unwrap_or_else(new), len, goes_back: true }
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        if !self.goes_back {
            return;
        }
        let mut bytes = std::mem::take(&mut self.bytes);
        if cfg!(test) {
            bytes.fill(0xA5);
        }
        let mut spare = spare();
        if spare.len() == MOST_SPARE {
            let least = (0..MOST_SPARE).min_by_key(|&n| spare[n].len()).filter(|&n| spare[n].len() < bytes.len());
            let Some(least) = least else { return };
            spare.swap_remove(least);
        }
        spare.push(bytes);
    }
}

impl Deref for Room {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl DerefMut for Room {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.bytes[..self.len]
    }
}

pub(super) enum Held {
    Own(Vec<u8>),
    Lent(Lent, Range<usize>),
}

impl Deref for Held {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Held::Own(bytes) => bytes,
            Held::Lent(room, part) => &room[part.clone()],
        }
    }
}

pub(crate) fn new_taken() -> u64 {
    NEW.swap(0, Relaxed)
}

pub(crate) fn len_of(asked: &[(u64, usize)]) -> usize {
    asked.iter().map(|(_, len)| len).sum()
}

impl Image<'_> {
    pub(super) fn bytes(&self, asked: &[(u64, usize)]) -> Option<Lent> {
        if asked.is_empty() {
            return Some(Lent::default());
        }
        if let Some(lends) = self.lends {
            return lends(asked);
        }
        let mut room = Room::of(len_of(asked));
        (self.read_all)(asked, &mut room).then(|| Arc::new(room))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smallest_that_fits_is_taken_and_none_far_too_large() {
        let mut spare: Vec<Vec<u8>> = [100, 40, 1_000, 60].map(|len| vec![0; len]).into();
        let mut taken = |len: usize| fitting(&mut spare, len).map(|bytes| bytes.len());
        assert_eq!([50, 50, 50, 50].map(&mut taken), [Some(60), Some(100), None, None]);
        assert_eq!([4, 125, 125].map(&mut taken), [None, Some(1_000), None]);
        assert_eq!(taken(40), Some(40));
    }

    #[test]
    fn a_room_is_as_long_as_asked_whatever_it_held_before() {
        let mut first = Room::kept_from_before(1_000);
        first.fill(7);
        assert_eq!((first.len(), first.bytes.len()), (1_000, 1_024));
        drop(first);
        let mut again = Room::kept_from_before(900);
        assert_eq!(again.len(), 900);
        again.fill(1);
        assert!(again.iter().all(|&byte| byte == 1));
        assert!(Room::of(LEAST - 1).iter().all(|&byte| byte == 0), "a small one is new");
    }
}
