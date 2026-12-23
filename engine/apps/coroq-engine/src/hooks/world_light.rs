// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering::Acquire};
use std::sync::{Mutex, OnceLock, PoisonError};

use coroq_game::hooks::{WorldLight, find_build_hooks};

const TIER: usize = 0x100;
const LAST_TIER: i32 = 3;
const ATLAS: usize = 0xF0;
const VOLUME: usize = 0xF4;
const LEVELS: usize = 0xF8;

type Make = extern "system" fn(i32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Shape {
    atlas: i32,
    volume: bool,
    levels: i32,
}

impl Shape {
    unsafe fn of(tiers: usize, tier: i32) -> Self {
        let row = tiers + tier.clamp(0, LAST_TIER) as usize * TIER;
        unsafe {
            Self {
                atlas: ((row + ATLAS) as *const i32).read_volatile(),
                volume: ((row + VOLUME) as *const u8).read_volatile() != 0,
                levels: ((row + LEVELS) as *const i32).read_volatile(),
            }
        }
    }
}

static MAKE: AtomicUsize = AtomicUsize::new(0);
static SITES: OnceLock<(usize, WorldLight)> = OnceLock::new();
static MADE: Mutex<Option<Shape>> = Mutex::new(None);

fn kept(made: Option<Shape>, there: bool, asked: Shape) -> bool {
    there && made == Some(asked)
}

fn made_as(asked: Shape, levels_before: i32) -> Option<Shape> {
    (levels_before == asked.levels).then_some(asked)
}

extern "system" fn make(tier: i32) {
    let original: Make = unsafe { std::mem::transmute(MAKE.load(Acquire)) };
    let Some((base, sites)) = SITES.get() else {
        original(tier);
        return;
    };
    let asked = unsafe { Shape::of(base + sites.tiers, tier) };
    let there = sites.made.iter().all(|&rva| unsafe { ((base + rva) as *const usize).read_volatile() } != 0);
    let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    if kept(*made, there, asked) {
        tracing::info!(
            tier,
            levels = asked.levels,
            "indirect light: what the title keeps of it around the camera stays through its renderer reset (COROQ_KEEP_WORLD_LIGHT)"
        );
        return;
    }
    let levels_before = unsafe { ((base + sites.levels) as *const i32).read_volatile() };
    original(tier);
    *made = made_as(asked, levels_before);
}

fn on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let Some(sites) = find_build_hooks(blake3_hex).and_then(|h| h.reflections).map(|r| r.world_light) else { return };
    if !on(std::env::var("COROQ_KEEP_WORLD_LIGHT").ok().as_deref()) {
        tracing::info!("indirect light: emptied at each renderer reset, as the title does (COROQ_KEEP_WORLD_LIGHT=0)");
        return;
    }
    let _ = SITES.set((base, sites));
    let f = sites.make;
    match unsafe { coroq_loader::detour(base + f.rva, f.entry, f.rip_relative, make as *const () as usize, &MAKE) } {
        Ok(()) => tracing::debug!("hook: the indirect light around the camera at title+{:#x}", f.rva),
        Err(e) => tracing::warn!("indirect light: title+{:#x} not hooked, it is emptied at each renderer reset: {e}", f.rva),
    }
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;
    use std::sync::atomic::AtomicI32;
    use std::sync::atomic::Ordering::{AcqRel, Release};

    use coroq_game::hooks::GuestFunction;

    use super::super::title_image;
    use super::*;

    const SHAPE: Shape = Shape { atlas: 16, volume: true, levels: 5 };

    #[test]
    fn the_light_stays_only_while_it_is_there_in_the_same_shape() {
        assert!(!kept(None, true, SHAPE), "never made");
        assert!(kept(Some(SHAPE), true, SHAPE));
        assert!(!kept(Some(SHAPE), false, SHAPE), "torn down since");
        for other in [Shape { atlas: 8, ..SHAPE }, Shape { volume: false, ..SHAPE }, Shape { levels: 4, ..SHAPE }] {
            assert!(!kept(Some(SHAPE), true, other), "{other:?}");
        }
    }

    #[repr(C)]
    struct Title {
        rows: [[u8; TIER]; 4],
        there: usize,
        levels: AtomicI32,
        made_with: AtomicI32,
        makings: AtomicI32,
    }

    static TITLE: AtomicUsize = AtomicUsize::new(0);

    extern "system" fn made_by_the_title(tier: i32) {
        let title = unsafe { &*(TITLE.load(Acquire) as *const Title) };
        let row = unsafe { Shape::of(title.rows.as_ptr() as usize, tier) };
        title.made_with.store(title.levels.swap(row.levels, AcqRel), Release);
        title.makings.fetch_add(1, AcqRel);
    }

    #[test]
    fn what_was_made_for_another_number_of_levels_is_made_again() {
        let mut title = Title { rows: [[0; TIER]; 4], there: 1, levels: 5.into(), made_with: 0.into(), makings: 0.into() };
        for (row, levels) in title.rows.iter_mut().zip([3, 5, 5, 5i32]) {
            row[LEVELS..LEVELS + 4].copy_from_slice(&levels.to_le_bytes());
        }
        let sites = WorldLight {
            make: GuestFunction { rva: 0, entry: &[], rip_relative: &[] },
            tiers: offset_of!(Title, rows),
            levels: offset_of!(Title, levels),
            made: [offset_of!(Title, there); 2],
        };
        TITLE.store(&raw const title as usize, Release);
        assert!(SITES.set((&raw const title as usize, sites)).is_ok(), "no other test hooks it");
        MAKE.store(made_by_the_title as *const () as usize, Release);
        let after = |tier| {
            make(tier);
            (title.made_with.load(Acquire), title.makings.load(Acquire))
        };
        assert_eq!([after(1), after(1), after(2)], [(5, 1); 3], "kept while the shape is the same");
        assert_eq!(after(0), (5, 2), "the title sizes it by the number of the time before");
        assert_eq!(after(0), (3, 3), "so it is made once more");
        assert_eq!([after(0), after(0)], [(3, 3); 2]);
        assert_eq!([after(3), after(3), after(3)], [(3, 4), (5, 5), (5, 5)]);
    }

    #[test]
    fn a_tier_outside_the_table_reads_the_row_the_title_would() {
        let mut table = vec![0u8; 4 * TIER];
        for (row, tier) in table.chunks_exact_mut(TIER).zip(1i32..) {
            row[ATLAS..ATLAS + 4].copy_from_slice(&(8 * tier).to_le_bytes());
            row[VOLUME] = u8::from(tier > 2);
            row[LEVELS..LEVELS + 4].copy_from_slice(&(tier + 1).to_le_bytes());
        }
        let of = |tier| unsafe { Shape::of(table.as_ptr() as usize, tier) };
        assert_eq!(of(0), Shape { atlas: 8, volume: false, levels: 2 });
        assert_eq!(of(3), Shape { atlas: 32, volume: true, levels: 5 });
        assert_eq!((of(-1), of(7)), (of(0), of(3)));
    }

    #[test]
    fn the_title_makes_it_from_the_three_fields_the_shape_reads() {
        let sites = find_build_hooks(title_image::BUILD).and_then(|h| h.reflections).expect("the build's sites").world_light;
        title_image::assert_holds(sites.make.rva, sites.make.entry);
        title_image::assert_holds(sites.make.rva + 0x32, &[0x8B, 0x90, ATLAS as u8, 0, 0, 0]);
        title_image::assert_holds(sites.make.rva + 0x38, &[0x8A, 0x88, VOLUME as u8, 0, 0, 0]);
        title_image::assert_holds(sites.make.rva + 0x3E, &[0x8B, 0x80, LEVELS as u8, 0, 0, 0]);
        title_image::assert_aims(&[(sites.tiers, 0x545_1E28, 0), (sites.make.rva, 0x570_97CD, 0)]);
        title_image::assert_aims(&[(sites.levels, 0xCD_437E, 0), (sites.levels, 0xCD_7243, 0)]);
    }

    #[test]
    fn it_is_kept_unless_turned_off() {
        assert!(on(None) && on(Some("1")) && on(Some("")));
        assert!(!on(Some("0")) && !on(Some(" 0 ")));
    }
}
