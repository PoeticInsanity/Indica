// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::title_image::{self, aims_at, with_pages, write};
use super::*;

const TOLD: usize = 0x16E_F800;
const HAS_ITS_OWN_QUEUE_NOW: usize = 0x840_D8B2;
const PICTURE: usize = 0x840_D8A8;
const TABLES: [usize; 2] = [0x840_D870, 0x840_D850];
const ENTRY: usize = 0x78;
const EMPTY: u8 = 0x80;

static NO_RAYS: AtomicBool = AtomicBool::new(false);

fn no_rays() -> bool {
    NO_RAYS.load(Relaxed)
}

fn a_title() -> usize {
    let pages = [0x93_C000..0x93_D000, 0x16E_F000..0x16F_0000, 0x1F9_1000..0x1F9_2000, 0x325_E000..0x325_F000];
    let base = with_pages(0x326_0000, &pages);
    let put = |rva: usize, bytes: &[u8]| write(base + rva, bytes);
    for (at, call) in [PREPARED, ASKED] {
        put(at - 4, &[0x48, 0x83, 0xEC, 0x28]);
        put(at, &call);
        put(at + 5, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);
    }
    put(PREPARES, &[0x88, 0x0D]);
    put(PREPARES + 2, &((TOLD - PREPARES - 6) as i32).to_le_bytes());
    put(PREPARES + 6, &[0xC3]);
    put(IN_FULL_OR_AT_REST.0, &IN_FULL_OR_AT_REST.1);
    put(HAS_ITS_OWN_QUEUE, &[0xB0, 0x01, 0xC3]);
    base
}

fn calls(base: usize) -> [Vec<u8>; 2] {
    [PREPARED, ASKED].map(|(at, _)| unsafe { std::slice::from_raw_parts((base + at) as *const u8, 5) }.to_vec())
}

#[test]
fn a_picture_decided_without_rays_prepares_nothing_for_them_and_any_other_is_the_title_s() {
    let base = a_title();
    unsafe { place(base, no_rays) }.expect("a title that is as it was read");
    let ask: extern "system" fn() -> u8 = unsafe { std::mem::transmute(base + ASKED.0 - 4) };
    let task: extern "system" fn(u8) = unsafe { std::mem::transmute(base + PREPARED.0 - 4) };
    let told = |in_full: u8| {
        task(in_full);
        unsafe { ((base + TOLD) as *const u8).read_volatile() }
    };
    let picture = |without_rays: bool| {
        NO_RAYS.store(without_rays, Relaxed);
        (ask(), told(1), told(0))
    };
    let the_title_s = (1, 1, 0);
    assert_eq!(picture(false), the_title_s);
    assert_eq!([&PICTURES, &RESTED].map(|n| n.load(Relaxed)), [1, 0]);
    assert_eq!(picture(true), (0, 0, 0));
    NO_RAYS.store(false, Relaxed);
    assert_eq!(told(1), 0, "what was decided holds for the whole picture");
    assert_eq!(picture(false), the_title_s, "rays again: everything is prepared as before");
    assert_eq!([&PICTURES, &RESTED].map(|n| n.load(Relaxed)), [4, 2]);
}

#[test]
fn a_title_with_other_code_is_left_as_it_is() {
    for (at, _) in [PREPARED, ASKED, (IN_FULL_OR_AT_REST.0, [0; 5])] {
        let base = a_title();
        write(base + at + 1, &[0x5A]);
        let before = calls(base);
        assert!(unsafe { place(base, no_rays) }.is_err(), "title+{at:#x}");
        assert_eq!(calls(base), before);
    }
}

#[test]
fn the_title_prepares_and_asks_where_it_was_read() {
    assert_eq!(title_image::BUILD, IMAGE);
    assert_eq!(aims_at(PREPARED.0, &PREPARED.1, 1, 0), PREPARES);
    assert_eq!(aims_at(ASKED.0, &ASKED.1, 1, 0), HAS_ITS_OWN_QUEUE);
    title_image::assert_holds(PREPARED.0 - 2, &[0x89, 0xD9]);
    title_image::assert_holds(PREPARED.0, &PREPARED.1);
    title_image::assert_holds(ASKED.0, &ASKED.1);
    title_image::assert_holds(IN_FULL_OR_AT_REST.0, &IN_FULL_OR_AT_REST.1);
    title_image::assert_holds(ASKED.0 + 9, &[0x88, 0x05]);
    title_image::assert_aims(&[(HAS_ITS_OWN_QUEUE_NOW, ASKED.0 + 11, 0)]);
}

#[repr(C, align(16))]
struct Groups([[u8; 16 + 16 * ENTRY]; 4]);

#[repr(C)]
struct Table {
    groups: u32,
    entries: u32,
    first: *mut Groups,
}

impl Table {
    fn with(entries: &[Vec<u8>]) -> Table {
        let mut groups = Box::new(Groups([[EMPTY; 16 + 16 * ENTRY]; 4]));
        for (k, entry) in entries.iter().enumerate() {
            let (group, slot) = (&mut groups.0[k % 4], k / 4);
            group[slot] = k as u8;
            group[16 + slot * ENTRY..][..ENTRY].copy_from_slice(entry);
        }
        Table { groups: 4, entries: entries.len() as u32, first: Box::into_raw(groups) }
    }

    fn held(&self) -> Vec<Vec<u8>> {
        let groups = unsafe { &(*self.first).0 };
        let full = |group: &[u8], slot: usize| (group[slot] != EMPTY).then(|| group[16 + slot * ENTRY..][..ENTRY].to_vec());
        let mut held: Vec<_> = groups.iter().flat_map(|group| (0..16).filter_map(|slot| full(group, slot))).collect();
        held.sort();
        assert_eq!(held.len(), self.entries as usize);
        held
    }
}

#[test]
fn what_the_title_built_for_the_rays_is_all_there_after_any_rest() {
    let Some((base, _turn)) = title_image::mapped_without_running() else { return };
    let prepares: extern "system" fn(u8) = unsafe { std::mem::transmute(base + PREPARES) };
    let picture = (base + PICTURE) as *mut u32;
    let table = |of: usize, which: u32| unsafe { &mut *((base + of) as *mut Table).add(which as usize) };
    let built = |of: usize| (0..40u8).map(|k| (0..ENTRY as u8).map(|at| k ^ at ^ of as u8).collect()).collect::<Vec<Vec<u8>>>();
    let before = unsafe { picture.read() };
    let as_mapped = TABLES.map(|of| [0, 1].map(|which| unsafe { std::ptr::read(table(of, which)) }));
    unsafe { picture.write(0) };
    for of in TABLES {
        *table(of, 0) = Table::with(&[]);
        *table(of, 1) = Table::with(&built(of));
    }
    for rests in 1..=65 {
        prepares(0);
        let now = unsafe { picture.read() };
        for of in TABLES {
            let mut all = built(of);
            all.sort();
            assert!(table(of, now).held() == all, "table {of:#x} after {rests} pictures at rest");
            assert!(table(of, 1 - now).held().is_empty());
        }
        unsafe { picture.write(1 - now) };
    }
    unsafe { picture.write(before) };
    for (of, pair) in TABLES.into_iter().zip(as_mapped) {
        for (which, mapped) in (0..).zip(pair) {
            *table(of, which) = mapped;
        }
    }
}

#[test]
fn it_rests_unless_told_not_to() {
    assert!([None, Some(""), Some("1"), Some("on")].into_iter().all(wanted));
    assert!([Some("0"), Some(" off "), Some("False"), Some("NO")].iter().all(|value| !wanted(*value)));
}
