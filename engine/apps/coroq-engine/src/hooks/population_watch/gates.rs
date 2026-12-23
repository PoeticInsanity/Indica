// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use super::said::{list, or_unread};

pub(super) trait Memory {
    fn read(&self, at: usize, into: &mut [u8]) -> bool;

    fn bytes<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        let mut into = [0; N];
        self.read(at, &mut into).then_some(into)
    }
    fn u8(&self, at: usize) -> Option<u8> {
        self.bytes::<1>(at).map(|b| b[0])
    }
    fn u16(&self, at: usize) -> Option<u16> {
        self.bytes(at).map(u16::from_le_bytes)
    }
    fn u32(&self, at: usize) -> Option<u32> {
        self.bytes(at).map(u32::from_le_bytes)
    }
    fn i32(&self, at: usize) -> Option<i32> {
        self.bytes(at).map(i32::from_le_bytes)
    }
    fn u64(&self, at: usize) -> Option<u64> {
        self.bytes(at).map(u64::from_le_bytes)
    }
    fn f32(&self, at: usize) -> Option<f32> {
        self.bytes(at).map(f32::from_le_bytes)
    }
    fn object(&self, at: usize) -> Option<usize> {
        self.u64(at).filter(|&p| p >= 0x1_0000 && p >> 47 == 0 && p % 4 == 0).map(|p| p as usize)
    }
}

const MIB: u32 = 1 << 20;

const SWITCH_ON: usize = 0x6AB_4CE5;
const TURN: usize = 0x6AB_4CA8;
const TURNS: usize = 0x7F5_6174;
const TURN_PLACES: usize = 0x7F5_6220;
const LAST_TURN: i32 = 0x1D;
const MOST_PLACES: usize = 0x7F5_6170;
const PLACES_KEPT: usize = 0xA92_2F10;
const PLACES_TAKEN: usize = 0xABB_E8C8;
const PLACE_POOLS: [usize; 4] = [0xA4B_9C48, 0x99A_B350, 0x99A_B310, 0x99A_B2E8];
const PLACES_ASKED: i64 = 20;
const STOPPED: usize = 0xA21_0C78;
const FLAGS: usize = 0xA21_0C64;
const MOST_VEHICLES: usize = 0x6AB_4CA4;
const VEHICLES: usize = 0xA21_0DA8;
const TASKS: usize = 0x99A_AD30;
const TASKS_TAKEN: [(usize, u16); 2] = [(0x3950, 0x1CC), (0x3952, 100)];
const ROUNDS: usize = 0x7F5_6200;
const DENSITY_PARTS: [usize; 9] =
    [0xA4A_7D14, 0xA4A_7D2C, 0xA4A_7D28, 0xA4A_7D0C, 0xA4A_7CF0, 0xA4A_7CFC, 0xA4A_7D08, 0xA4A_7D38, 0xA4A_7D40];
const DENSITY_MOST: usize = 0xA4A_7D1C;
const ZONES: usize = 0x7F4_AC7C;
const ZONES_MOST: u32 = 64;
const ZONE_FLAGS: usize = 0x7F4_AC84;
const ROADS_READY: usize = 0xAA5_52D0;
const ROADS_SHUT: usize = 0xA15_19F1;
const ROADS: usize = 0xA9E_88C0;
const REGIONS: usize = 0xC30;
const REGIONS_MOST: usize = 0x12C0;
const REGION_LINKS: usize = 0x58;
const LINKS_FOUND: usize = 0x7F5_6204;
const LINKS_KEPT: usize = 0x7F5_6208;
const LINKS_ASIDE: usize = 0x7F4_A0A4;
const LINKS_WITHIN: usize = 0x7F5_6E28;
const EVENT: usize = 0xAB5_CEE8;
const EVENT_LISTS: [(usize, usize); 2] = [(0xAB5_CE98, 0xAB5_CEA0), (0xAB5_CEA8, 0xAB5_CEB0)];

const CLOCK_MS: usize = 0xABB_EF40;
const ENOUGH_AT_MS: usize = 0xA1E_8AA8;
const KINDS_LOADED: usize = 0xA1E_8AB0;
const KINDS_LISTED: usize = 0xA1E_8AB8;
const KINDS_COMING: usize = 0xA1E_8ABC;
const KINDS_WANTED: usize = 0x928_EF9C;

const LOADED: usize = 0x926_5380;
const COMING_PEOPLE: usize = 0x751_A590;
const COMING_VEHICLES: usize = 0x751_A594;
const SETTING_BYTES: usize = 0x6C0_4F58;
const SETTING_SHARE: usize = 0x6C0_4F5C;
const SETTING_TAKEN: usize = 0x926_5358;
const MIPS_USED: usize = 0x9C3_E120;
pub(super) const MIPS_BUDGETS: usize = 0x98D_26E0;
pub(super) const MIPS_CATEGORIES: usize = 10;
const MIPS_OF_ALL: usize = 2;
const MIPS_OF_VEHICLES: usize = 3;
const VEHICLES_RATIO: usize = 0x9DF_79E4;
const OVER_ALL: usize = 0x9DF_79E0;
const MAY_ASK_PEOPLE: usize = 0x6D3_0FED;
const MAY_ASK_VEHICLES: usize = 0x6D3_0FEE;

pub(super) fn tolerance(short_ms: u32) -> u32 {
    match short_ms {
        0..=5_000 => 0,
        5_001..=15_000 => 1,
        15_001..=45_000 => 2 + (short_ms - 15_000) / 5_000,
        _ => 9 + (short_ms - 45_000) / 10_000,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Kinds {
    loaded: u32,
    wanted: u32,
    listed: u32,
    coming: u32,
    short_ms: u32,
}

impl Kinds {
    fn least(&self) -> u32 {
        let wanted = self.wanted.max(1);
        let least = wanted - tolerance(self.short_ms).min(wanted - 1);
        if self.listed == 0 { 1 } else { least.min(self.listed) }
    }

    fn enough(&self) -> bool {
        self.loaded >= self.least()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shares {
    pub(super) taken: u32,
    pub(super) of_setting: u32,
    pub(super) share: f32,
}

impl Shares {
    pub(super) fn vehicles_limit(&self, budget_of_all: u32) -> u32 {
        let all = (150 * MIB).wrapping_add(budget_of_all).wrapping_add(self.of_setting as f32 as u32);
        let left = (self.of_setting as f32 as u32).saturating_sub(self.taken.min(all)) >> 20;
        let part = ((left as f32 + 0.5) * (1.0 - self.share).clamp(0.0, 1.0)) as u32;
        (part << 20).wrapping_add(150 * MIB)
    }
}

pub(super) struct Title<'a, M> {
    pub(super) memory: &'a M,
    pub(super) base: usize,
}

impl<M: Memory> Title<'_, M> {
    fn at(&self, rva: usize) -> usize {
        self.base + rva
    }

    fn places(&self) -> Option<i64> {
        let m = self.memory;
        let kept = PLACES_ASKED + i64::from(m.i32(m.object(self.at(PLACES_KEPT))? + 0x38)?);
        let taken = i64::from(m.i32(m.object(self.at(PLACES_TAKEN))? + 0x10)?);
        let mut left = i64::from(m.i32(self.at(MOST_PLACES))?) - kept - taken;
        for pool in PLACE_POOLS {
            let pool = m.object(self.at(pool))?;
            left = left.min(i64::from(m.i32(pool + 0xC)?) - i64::from(m.i32(pool + 0x10)?) - kept);
        }
        Some(left)
    }

    fn tasks(&self) -> Option<u16> {
        let tasks = self.memory.object(self.at(TASKS))?;
        let mut left = u16::MAX;
        for (taken, most) in TASKS_TAKEN {
            left = left.min(most.saturating_sub(self.memory.u16(tasks + taken)?));
        }
        Some(left)
    }

    fn turn_left(&self) -> Option<bool> {
        let turn = self.memory.i32(self.at(TURN))?;
        if turn > LAST_TURN || turn >= self.memory.i32(self.at(TURNS))? {
            return Some(false);
        }
        Some(self.memory.i32(self.at(TURN_PLACES) + 4 * usize::try_from(turn).ok()?)? != -1)
    }

    fn roads_open(&self) -> Option<bool> {
        Some(self.memory.u8(self.at(ROADS_READY))? == 1 && self.memory.u8(self.at(ROADS_SHUT))? == 0)
    }

    fn regions(&self) -> Option<usize> {
        let mut regions = vec![0; 8 * REGIONS_MOST];
        if !self.memory.read(self.memory.object(self.at(ROADS))? + REGIONS, &mut regions) {
            return None;
        }
        let loaded = |region: &[u8]| {
            let region = region.try_into().map_or(0, usize::from_le_bytes);
            region != 0 && self.memory.u16(region + REGION_LINKS).is_some_and(|links| links != 0)
        };
        Some(regions.chunks_exact(8).filter(|region| loaded(region)).count())
    }

    fn density(&self) -> Option<f32> {
        let mut density = 1.0;
        for part in DENSITY_PARTS {
            density *= self.memory.f32(self.at(part))?;
        }
        let most = self.memory.f32(self.at(DENSITY_MOST))?;
        Some(if density < most { density } else { most })
    }

    fn zone_open(&self) -> Option<bool> {
        for zone in 0..self.memory.u32(self.at(ZONES))?.min(ZONES_MOST) as usize {
            if self.memory.u8(self.at(ZONE_FLAGS) + 8 * zone)? != 0 {
                return Some(false);
            }
        }
        Some(true)
    }

    fn no_event(&self) -> Option<bool> {
        let m = self.memory;
        let event = m.u64(self.at(EVENT))? as usize;
        if event != 0 && m.u8(event + 0x2C)? & 0xFE == 2 {
            return Some(false);
        }
        for (list, count) in EVENT_LISTS {
            let events = m.u64(self.at(list))? as usize;
            for k in 0..usize::from(m.u16(self.at(count))?) {
                let event = m.object(events + 8 * k)?;
                if m.u32(event + 0x1C)? == 1 && m.u32(event + 0x20)? != 0 {
                    return Some(false);
                }
            }
        }
        Some(true)
    }

    fn kinds(&self) -> Option<Kinds> {
        let read = |rva| self.memory.u32(self.at(rva));
        Some(Kinds {
            loaded: read(KINDS_LOADED)?,
            wanted: read(KINDS_WANTED)?,
            listed: read(KINDS_LISTED)?,
            coming: read(KINDS_COMING)?,
            short_ms: read(CLOCK_MS)?.wrapping_sub(read(ENOUGH_AT_MS)?),
        })
    }

    fn gates(&self) -> [(&'static str, Option<bool>); 13] {
        let m = self.memory;
        let vehicles_left = || Some(i64::from(m.i32(self.at(MOST_VEHICLES))?) - i64::from(m.i32(self.at(VEHICLES))?));
        [
            ("switch", m.u8(self.at(SWITCH_ON)).map(|on| on == 1)),
            ("places", self.places().map(|left| left > 0)),
            ("stopped", m.u8(self.at(STOPPED)).map(|on| on == 0)),
            ("flags", m.u8(self.at(FLAGS)).map(|flags| flags & 1 == 0)),
            ("vehicles", vehicles_left().map(|left| left > 0)),
            ("tasks", self.tasks().map(|left| left != 0)),
            ("rounds", m.u8(self.at(ROUNDS)).map(|rounds| rounds & 1 == 1)),
            ("density", self.density().map(|density| density.is_nan() || density > 0.0)),
            ("zones", self.zone_open()),
            ("events", self.no_event()),
            ("roads", self.roads_open()),
            ("turns", self.turn_left()),
            ("kinds", self.kinds().map(|kinds| kinds.enough())),
        ]
    }

    pub(super) fn closed(&self) -> String {
        let shut: Vec<String> = self
            .gates()
            .into_iter()
            .filter(|(_, open)| *open != Some(true))
            .map(|(name, open)| if open.is_none() { format!("{name}?") } else { name.to_owned() })
            .collect();
        if shut.is_empty() { "-".to_owned() } else { shut.join(",") }
    }

    pub(super) fn mips_used(&self) -> Option<[u64; MIPS_CATEGORIES]> {
        self.categories(MIPS_USED)
    }

    pub(super) fn mips_budgets(&self) -> Option<[u64; MIPS_CATEGORIES]> {
        self.categories(MIPS_BUDGETS)
    }

    fn categories(&self, rva: usize) -> Option<[u64; MIPS_CATEGORIES]> {
        let mut bytes = [0; MIPS_CATEGORIES];
        for (k, bytes) in bytes.iter_mut().enumerate() {
            *bytes = self.memory.u64(self.at(rva) + 8 * k)?;
        }
        Some(bytes)
    }

    pub(super) fn shares(&self) -> Option<Shares> {
        Some(Shares {
            taken: self.memory.u32(self.at(SETTING_TAKEN))?,
            of_setting: self.memory.u32(self.at(SETTING_BYTES))?,
            share: self.memory.f32(self.at(SETTING_SHARE))?,
        })
    }

    fn vehicles_memory(&self) -> Option<(u32, u32)> {
        let m = self.memory;
        let used = m.u32(self.at(LOADED) + 8)?
            .wrapping_add(self.mips_used()?[MIPS_OF_VEHICLES] as u32)
            .wrapping_add(m.u32(self.at(LOADED) + 12)?)
            .wrapping_add(m.u32(self.at(COMING_VEHICLES))?);
        Some((used, self.shares()?.vehicles_limit(self.mips_budgets()?[MIPS_OF_ALL] as u32)))
    }
}

fn mb(bytes: u32) -> String {
    format!("{:.1}", f64::from(bytes) / f64::from(MIB))
}

impl<M: Memory> fmt::Display for Title<'_, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = self.memory;
        let numbers = |rva: usize, count: usize| list((0..count).map(|k| or_unread(m.u32(self.at(rva) + 4 * k))));
        let megabytes = |rva: usize, count: usize| list((0..count).map(|k| or_unread(m.u32(self.at(rva) + 4 * k).map(mb))));
        write!(
            f,
            "closed={} vehicles={} places={} tasks={} regions={} links={}/{}/{} within={} turn={}/{} density={}",
            self.closed(),
            numbers(VEHICLES, 7),
            or_unread(self.places()),
            or_unread(self.tasks()),
            or_unread(self.regions()),
            or_unread(m.u32(self.at(LINKS_FOUND))),
            or_unread(m.u32(self.at(LINKS_KEPT))),
            or_unread(m.u32(self.at(LINKS_ASIDE))),
            or_unread(m.f32(self.at(LINKS_WITHIN)).map(|metres| format!("{metres:.0}"))),
            or_unread(m.i32(self.at(TURN))),
            or_unread(m.i32(self.at(TURNS))),
            or_unread(self.density().map(|density| format!("{density:.3}"))),
        )?;
        match self.kinds() {
            Some(k) => write!(
                f,
                " kinds={}/{} wanted={} listed={} coming={} short_ms={}",
                k.loaded,
                k.least(),
                k.wanted,
                k.listed,
                k.coming,
                k.short_ms
            )?,
            None => write!(f, " kinds=?")?,
        }
        let (used, most) = self.vehicles_memory().unzip();
        write!(
            f,
            " vehicles_mb={}/{} ratio={} loaded_mb={} coming_mb={} may_ask={}/{} over_all={} mips_mb={}",
            or_unread(used.map(mb)),
            or_unread(most.map(mb)),
            or_unread(m.f32(self.at(VEHICLES_RATIO)).map(|ratio| format!("{ratio:.3}"))),
            megabytes(LOADED, 5),
            megabytes(COMING_PEOPLE, 2),
            or_unread(m.u8(self.at(MAY_ASK_VEHICLES))),
            or_unread(m.u8(self.at(MAY_ASK_PEOPLE))),
            or_unread(m.u8(self.at(OVER_ALL))),
            or_unread(self.mips_used().map(|mips| list(mips.map(|bytes| format!("{:.1}", bytes as f64 / f64::from(MIB)))))),
        )
    }
}

#[cfg(test)]
mod tests;
