// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{RefCell, UnsafeCell};
use std::fmt;
use std::mem::MaybeUninit;
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use crate::diag::turns::Turns;
use crate::presentation::middle_image;

pub(crate) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_PLACES_TOGETHER";

const ROOM: usize = 64 << 10;
const TOO_LARGE: usize = ROOM / 8;

struct Place(UnsafeCell<MaybeUninit<u8>>);

unsafe impl Sync for Place {}

#[derive(Clone, Default)]
pub(crate) struct Bytes {
    within: Option<Arc<[Place]>>,
    from: u32,
    len: u32,
}

struct Room {
    places: Arc<[Place]>,
    used: usize,
}

thread_local! {
    static OPEN: RefCell<Option<Room>> = const { RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    static FOR_TEST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(super) fn together() -> bool {
    #[cfg(test)]
    if let Some(on) = FOR_TEST.get() {
        return on;
    }
    static TURNS: Turns = Turns::of(SWITCH);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| middle_image::brings(SWITCH)) && TURNS.on()
}

#[cfg(test)]
pub(super) fn with<T>(on: bool, works: impl FnOnce() -> T) -> T {
    let before = FOR_TEST.replace(Some(on));
    let made = works();
    FOR_TEST.set(before);
    made
}

impl Room {
    fn of(len: usize) -> Room {
        Room { places: unsafe { Arc::new_uninit_slice(len).assume_init() }, used: 0 }
    }

    fn has(&self, len: usize) -> bool {
        self.places.len() - self.used >= len
    }

    fn keeps(&mut self, bytes: &[u8]) -> Bytes {
        let (from, places) = (self.used, &self.places[self.used..][..bytes.len()]);
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), places.as_ptr().cast::<u8>().cast_mut(), bytes.len()) };
        self.used += bytes.len();
        Bytes { within: Some(self.places.clone()), from: from as u32, len: bytes.len() as u32 }
    }
}

impl Bytes {
    pub(super) fn is_told(&mut self, from: usize, bytes: &[u8]) {
        let mut now = self.to_vec();
        now[from..][..bytes.len()].copy_from_slice(bytes);
        *self = now.into();
    }
}

impl From<&[u8]> for Bytes {
    fn from(bytes: &[u8]) -> Bytes {
        if bytes.is_empty() {
            return Bytes::default();
        }
        if bytes.len() > TOO_LARGE || !together() {
            return Room::of(bytes.len()).keeps(bytes);
        }
        OPEN.with_borrow_mut(|open| match open {
            Some(room) if room.has(bytes.len()) => room.keeps(bytes),
            _ => open.insert(Room::of(ROOM)).keeps(bytes),
        })
    }
}

impl<const LEN: usize> From<&[u8; LEN]> for Bytes {
    fn from(bytes: &[u8; LEN]) -> Bytes {
        bytes[..].into()
    }
}

impl<const LEN: usize> From<[u8; LEN]> for Bytes {
    fn from(bytes: [u8; LEN]) -> Bytes {
        bytes[..].into()
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Bytes {
        bytes[..].into()
    }
}

impl Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        let Some(places) = &self.within else { return &[] };
        let places = &places[self.from as usize..][..self.len as usize];
        unsafe { std::slice::from_raw_parts(places.as_ptr().cast(), places.len()) }
    }
}

impl PartialEq for Bytes {
    fn eq(&self, other: &Bytes) -> bool {
        self[..] == other[..]
    }
}

impl Eq for Bytes {}

#[cfg(test)]
impl PartialEq<Vec<u8>> for Bytes {
    fn eq(&self, other: &Vec<u8>) -> bool {
        self[..] == other[..]
    }
}

#[cfg(test)]
impl PartialEq<Bytes> for [u8] {
    fn eq(&self, other: &Bytes) -> bool {
        self == &other[..]
    }
}

#[cfg(test)]
impl FromIterator<u8> for Bytes {
    fn from_iter<T: IntoIterator<Item = u8>>(bytes: T) -> Bytes {
        bytes.into_iter().collect::<Vec<u8>>().into()
    }
}

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self[..].fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(n: usize) -> Vec<u8> {
        (0..n * 7 % 41).map(|k| (n * 31 + k) as u8).collect()
    }

    #[test]
    fn what_is_kept_stays_as_it_was_given_whatever_comes_after_it() {
        for on in [false, true] {
            let kept: Vec<Bytes> = with(on, || (0..5000).map(|n| some(n).into()).collect());
            assert!(kept.iter().enumerate().all(|(n, bytes)| bytes[..] == some(n)), "together: {on}");
            let rooms = kept.windows(2).filter(|two| match (&two[0].within, &two[1].within) {
                (Some(one), Some(other)) => Arc::ptr_eq(one, other),
                _ => false,
            });
            assert_eq!(rooms.count() > 4000, on);
        }
    }

    #[test]
    fn a_room_goes_once_nothing_in_it_is_kept() {
        let gone = with(true, || {
            let kept: Vec<Bytes> = (0..3000).map(|n| [(n % 251) as u8; 30].into()).collect();
            let (first, last) = (kept[0].clone(), kept[2999].clone());
            let rooms = [&first, &last].map(|bytes| Arc::downgrade(bytes.within.as_ref().expect("a room")));
            drop(kept);
            assert_eq!((first[..].to_vec(), last[..].to_vec()), (vec![0; 30], vec![238; 30]));
            drop((first, last));
            rooms.map(|room| room.upgrade().is_none())
        });
        assert_eq!(gone, [true, false], "the last one is still open");
    }

    #[test]
    fn what_one_thread_keeps_another_reads_and_lets_go() {
        let kept: Vec<Bytes> = with(true, || (0..200).map(|n| some(n).into()).collect());
        let read = std::thread::spawn(move || kept.iter().enumerate().all(|(n, bytes)| bytes[..] == some(n)));
        assert!(read.join().expect("it is read"));
        let after: Vec<Bytes> = with(true, || (0..200).map(|n| some(n + 1).into()).collect());
        assert!(after.iter().enumerate().all(|(n, bytes)| bytes[..] == some(n + 1)));
    }

    fn passes<T: Clone>(of: impl Fn(&[u8]) -> T, first: impl Fn(&T) -> u8) -> [f64; 2] {
        const PLACES: usize = 10_000;
        let read: Vec<u8> = (0..PLACES * 128).map(|n| (n * 31 % 253) as u8).collect();
        let mut times: Vec<f64> = (0..200)
            .map(|_| {
                let since = std::time::Instant::now();
                let place =
                    |n: usize| (n as u64, of(&read[n * 128..][..48 + n % 3 * 16]), of(&read[n * 128 + 8..][..48 + n % 3 * 16]));
                let patches: Vec<(u64, T, T)> = (0..PLACES).map(place).collect();
                let back: Vec<(u64, T, T)> = patches.iter().map(|(at, was, _)| (*at, was.clone(), was.clone())).collect();
                let sum: u64 = back.iter().map(|(at, was, _)| at ^ u64::from(first(was))).sum();
                std::hint::black_box(sum);
                drop((patches, back));
                since.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        times.sort_by(f64::total_cmp);
        [times[20], times[100]]
    }

    #[test]
    #[ignore = "times what ten thousand places take, kept together or each on its own"]
    fn what_ten_thousand_places_take() {
        for _ in 0..3 {
            let alone = passes(<[u8]>::to_vec, |bytes| bytes[0]);
            let [apart, together] =
                [false, true].map(|on| with(on, || passes(|bytes: &[u8]| Bytes::from(bytes), |bytes| bytes[0])));
            println!(
                "ms, the tenth best and the middle one of 200: vectors {alone:.3?}, bytes apart {apart:.3?}, together {together:.3?}"
            );
        }
    }

    #[test]
    fn nothing_takes_no_room() {
        assert!(with(true, || Bytes::from(Vec::new())).within.is_none());
        assert_eq!(Bytes::default(), Bytes::from(&[]));
        assert_eq!(size_of::<Bytes>(), size_of::<Vec<u8>>());
    }
}
