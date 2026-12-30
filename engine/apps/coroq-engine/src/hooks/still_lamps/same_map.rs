// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;

use super::{FIRST_MAP, LAMP, LAMPS, MAP, PLACE_LEN, PLACES, SHEETS, Sheet, Title, read};

pub(super) const COUNT: usize = 0x849_BCB0;
const WHICH_OF_ITS_MAPS: usize = 0x254;
pub(super) const OF_ITS_LAMP: usize = 0x138;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Who {
    pub(super) lamp: [u32; 2],
    pub(super) which: u8,
}

#[derive(Clone, Copy)]
pub(super) struct Given {
    pub(super) who: Who,
    pub(super) map: usize,
    pub(super) size: [u16; 3],
}

pub(super) fn as_before(given: &[Option<Given>; LAMPS], last: &[Option<Who>; LAMPS]) -> Option<[Option<usize>; LAMPS]> {
    let mut free: [Option<[u16; 3]>; LAMPS] = [None; LAMPS];
    for given in given.iter().flatten() {
        if free[given.map].replace(given.size).is_some() {
            return None;
        }
    }
    let mut to = [None; LAMPS];
    for its_own in [true, false] {
        for (to, given) in to.iter_mut().zip(given) {
            let Some(given) = given.as_ref().filter(|_| to.is_none()) else { continue };
            let suits = |&map: &usize| free[map] == Some(given.size) && (!its_own || last[map] == Some(given.who));
            *to = (0..LAMPS).map(|ahead| (given.map + ahead) % LAMPS).find(suits);
            if let Some(map) = *to {
                free[map] = None;
            }
        }
    }
    Some(to)
}

impl Title {
    pub(super) unsafe fn gives_the_same_maps(self, last: &mut [Option<Who>; LAMPS]) -> usize {
        let count = usize::try_from(unsafe { read::<i32>(self.0 + COUNT) }).unwrap_or(0).min(LAMPS);
        let sheet = |rank: usize| self.0 + SHEETS + rank * size_of::<Sheet>();
        let record = |map: usize| self.0 + PLACES + (FIRST_MAP + map) * PLACE_LEN;
        let given: [Option<Given>; LAMPS] = from_fn(|rank| {
            let at = Some(sheet(rank)).filter(|_| rank < count)?;
            let who = unsafe { Who { lamp: read(at + LAMP), which: read(at + WHICH_OF_ITS_MAPS) } };
            let map = usize::try_from(unsafe { read::<i16>(at + MAP) }).ok()?.checked_sub(FIRST_MAP)?;
            (who.lamp != [0; 2] && map < LAMPS).then(|| Given { who, map, size: unsafe { read(record(map)) } })
        });
        let Some(to) = as_before(&given, last) else { return 0 };
        let values: [u32; LAMPS] = from_fn(|map| unsafe { read(record(map) + OF_ITS_LAMP) });
        let mut spared = 0;
        for (rank, (given, map)) in given.iter().zip(to).enumerate() {
            let Some((given, map)) = given.as_ref().zip(map) else { continue };
            let before = last[map].replace(given.who);
            if map != given.map {
                spared += usize::from(before == Some(given.who));
                unsafe {
                    ((sheet(rank) + MAP) as *mut i16).write_unaligned((FIRST_MAP + map) as i16);
                    ((record(map) + OF_ITS_LAMP) as *mut u32).write_unaligned(values[given.map]);
                }
            }
        }
        spared
    }
}
