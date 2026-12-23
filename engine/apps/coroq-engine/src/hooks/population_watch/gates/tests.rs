// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::fake::{BASE, Fake};
use super::super::super::title_image::assert_aims;
use super::*;

struct Open {
    title: Fake,
    kept: usize,
    taken: usize,
    pools: [usize; 4],
    tasks: usize,
}

fn open() -> Open {
    let mut title = Fake::title();
    title.set(SWITCH_ON, [1]);
    title.set(TURN, 3i32.to_le_bytes());
    title.set(TURNS, 24i32.to_le_bytes());
    title.set(TURN_PLACES + 12, 77i32.to_le_bytes());
    title.set(MOST_PLACES, 200i32.to_le_bytes());
    let kept = title.add_object(PLACES_KEPT, 0x40);
    title.put(kept + 0x38, 10i32.to_le_bytes());
    let taken = title.add_object(PLACES_TAKEN, 0x20);
    title.put(taken + 0x10, 50i32.to_le_bytes());
    let pools = PLACE_POOLS.map(|pool| title.add_object(pool, 0x20));
    for pool in pools {
        title.put(pool + 0xC, 300i32.to_le_bytes());
        title.put(pool + 0x10, 100i32.to_le_bytes());
    }
    title.set(MOST_VEHICLES, 100i32.to_le_bytes());
    for (k, count) in [41u32, 30, 5, 3, 2, 1, 0].into_iter().enumerate() {
        title.set(VEHICLES + 4 * k, count.to_le_bytes());
    }
    let tasks = title.add_object(TASKS, 0x4000);
    title.put(tasks + 0x3950, 60u16.to_le_bytes());
    title.put(tasks + 0x3952, 12u16.to_le_bytes());
    title.set(ROUNDS, [1]);
    title.set(ROADS_READY, [1]);
    let roads = title.add_object(ROADS, REGIONS + 8 * REGIONS_MOST);
    for (region, links) in [(7, 12u16), (8, 0), (4_799, 3)] {
        let at = title.add_object(ROADS, 0x60);
        title.put(at + REGION_LINKS, links.to_le_bytes());
        title.put(roads + REGIONS + 8 * region, (at as u64).to_le_bytes());
    }
    title.put(roads + REGIONS + 8 * 9, 0x7000_0000u64.to_le_bytes());
    title.set(ROADS, (roads as u64).to_le_bytes());
    title.set(LINKS_FOUND, 410u32.to_le_bytes());
    title.set(LINKS_KEPT, 96u32.to_le_bytes());
    title.set(LINKS_ASIDE, 6u32.to_le_bytes());
    title.set(LINKS_WITHIN, 285.4f32.to_le_bytes());
    for part in DENSITY_PARTS {
        title.set(part, 1f32.to_le_bytes());
    }
    title.set(DENSITY_PARTS[5], 0.75f32.to_le_bytes());
    title.set(DENSITY_MOST, 3f32.to_le_bytes());
    title.set(CLOCK_MS, 100_000u32.to_le_bytes());
    title.set(ENOUGH_AT_MS, 99_000u32.to_le_bytes());
    title.set(KINDS_WANTED, 8u32.to_le_bytes());
    title.set(KINDS_LOADED, 8u32.to_le_bytes());
    title.set(KINDS_LISTED, 20u32.to_le_bytes());
    title.set(KINDS_COMING, 2u32.to_le_bytes());
    Open { title, kept, taken, pools, tasks }
}

fn read(memory: &Fake) -> Title<'_, Fake> {
    Title { memory, base: BASE }
}

#[test]
fn vehicles_come_in_when_every_gate_is_open() {
    let open = open();
    assert_eq!(read(&open.title).closed(), "-");
    assert_eq!(read(&open.title).places(), Some(120));
    assert_eq!(read(&open.title).tasks(), Some(88));
}

#[test]
fn a_gate_closed_alone_is_the_only_one_told() {
    let cases: [(&str, fn(&mut Open)); 26] = [
        ("switch", |o| o.title.set(SWITCH_ON, [0])),
        ("places", |o| o.title.set(MOST_PLACES, 80i32.to_le_bytes())),
        ("places", |o| o.title.put(o.kept + 0x38, 180i32.to_le_bytes())),
        ("places", |o| o.title.put(o.taken + 0x10, 170i32.to_le_bytes())),
        ("places", |o| o.title.put(o.pools[0] + 0x10, 270i32.to_le_bytes())),
        ("places", |o| o.title.put(o.pools[3] + 0xC, 130i32.to_le_bytes())),
        ("stopped", |o| o.title.set(STOPPED, [1])),
        ("flags", |o| o.title.set(FLAGS, [3])),
        ("vehicles", |o| o.title.set(VEHICLES, 100u32.to_le_bytes())),
        ("tasks", |o| o.title.put(o.tasks + 0x3950, 0x1CCu16.to_le_bytes())),
        ("tasks", |o| o.title.put(o.tasks + 0x3952, 120u16.to_le_bytes())),
        ("rounds", |o| o.title.set(ROUNDS, [0])),
        ("density", |o| o.title.set(DENSITY_PARTS[8], 0f32.to_le_bytes())),
        ("density", |o| o.title.set(DENSITY_MOST, 0f32.to_le_bytes())),
        ("zones", |o| {
            o.title.set(ZONES, 1u32.to_le_bytes());
            o.title.set(ZONE_FLAGS, [1]);
        }),
        ("zones", |o| {
            o.title.set(ZONES, 3u32.to_le_bytes());
            o.title.set(ZONE_FLAGS + 16, [1]);
        }),
        ("events", |o| {
            let event = o.title.add_object(EVENT, 0x30);
            o.title.put(event + 0x2C, [3]);
        }),
        ("events", |o| {
            let list = o.title.add_object(EVENT_LISTS[1].0, 8);
            let event = o.title.add_object(EVENT_LISTS[1].0, 0x30);
            o.title.set(EVENT_LISTS[1].0, (list as u64).to_le_bytes());
            o.title.set(EVENT_LISTS[1].1, 1u16.to_le_bytes());
            o.title.put(list, (event as u64).to_le_bytes());
            o.title.put(event + 0x1C, 1u32.to_le_bytes());
            o.title.put(event + 0x20, 7u32.to_le_bytes());
        }),
        ("roads", |o| o.title.set(ROADS_READY, [0])),
        ("roads", |o| o.title.set(ROADS_SHUT, [1])),
        ("turns", |o| o.title.set(TURN, 0x1Ei32.to_le_bytes())),
        ("turns", |o| o.title.set(TURNS, 3i32.to_le_bytes())),
        ("turns", |o| o.title.set(TURN_PLACES + 12, (-1i32).to_le_bytes())),
        ("kinds", |o| o.title.set(KINDS_LOADED, 7u32.to_le_bytes())),
        ("kinds", |o| {
            o.title.set(KINDS_LOADED, 5u32.to_le_bytes());
            o.title.set(ENOUGH_AT_MS, 85_000u32.to_le_bytes());
        }),
        ("kinds", |o| {
            o.title.set(KINDS_LOADED, 0u32.to_le_bytes());
            o.title.set(KINDS_LISTED, 0u32.to_le_bytes());
        }),
    ];
    for (k, (gate, close)) in cases.into_iter().enumerate() {
        let mut open = open();
        close(&mut open);
        assert_eq!(read(&open.title).closed(), gate, "case {k}");
    }
}

#[test]
fn a_flag_past_the_last_zone_or_an_event_that_has_ended_closes_nothing() {
    let mut open = open();
    open.title.set(ZONES, 2u32.to_le_bytes());
    open.title.set(ZONE_FLAGS + 16, [1]);
    let event = open.title.add_object(EVENT, 0x30);
    open.title.put(event + 0x2C, [1]);
    assert_eq!(read(&open.title).closed(), "-");
}

#[test]
fn what_cannot_be_read_is_told_and_never_said_open() {
    let mut open = open();
    for object in [open.pools[2], open.tasks] {
        open.title.free(object);
    }
    assert_eq!(read(&open.title).closed(), "places?,tasks?");
    let line = read(&open.title).to_string();
    assert!(line.starts_with("closed=places?,tasks? vehicles=41/30/5/3/2/1/0 places=? tasks=? regions=2 "), "{line}");
    let nothing = Fake::default();
    let closed = read(&nothing).closed();
    assert_eq!(closed.split(',').count(), read(&nothing).gates().len(), "{closed}");
    assert!(closed.split(',').all(|gate| gate.ends_with('?')), "{closed}");
}

#[test]
fn fewer_kinds_are_enough_the_longer_they_are_missing() {
    for (short_ms, kinds) in [
        (0, 0),
        (5_000, 0),
        (5_001, 1),
        (15_000, 1),
        (15_001, 2),
        (19_999, 2),
        (20_000, 3),
        (45_000, 8),
        (45_001, 9),
        (54_999, 9),
        (55_000, 10),
    ] {
        assert_eq!(tolerance(short_ms), kinds, "{short_ms} ms");
        let title_s = |ms: u32| {
            let (rest, more) = if ms < 45_001 { (ms - 15_000, 1) } else { (30_000, (ms - 45_000) / 10_000 + 2) };
            (((rest & 0xFFFF) >> 3) * 0x1A37 >> 22) + more + 1
        };
        if short_ms > 15_000 {
            assert_eq!(tolerance(short_ms), title_s(short_ms), "{short_ms} ms");
        }
    }
    let kinds = Kinds { loaded: 0, wanted: 8, listed: 20, coming: 0, short_ms: 0 };
    for (wanted, listed, short_ms, least) in
        [(8, 20, 0, 8), (8, 20, 6_000, 7), (8, 20, 15_001, 6), (8, 20, 60_000, 1), (0, 20, 0, 1), (8, 5, 0, 5), (8, 0, 0, 1)]
    {
        let kinds = Kinds { wanted, listed, short_ms, ..kinds };
        assert_eq!(kinds.least(), least, "{kinds:?}");
        assert!(!Kinds { loaded: least - 1, ..kinds }.enough() && Kinds { loaded: least, ..kinds }.enough(), "{kinds:?}");
    }
}

#[test]
fn vehicles_have_half_of_what_the_setting_leaves_above_their_150_mb() {
    let shares = Shares { taken: 0, of_setting: 350 * MIB, share: 0.5 };
    for (taken_mb, share, limit_mb) in
        [(0, 0.5, 325), (100, 0.5, 275), (351, 0.5, 150), (0, 1.0, 150), (0, 0.0, 500), (0, -1.0, 500), (349, 0.0, 151)]
    {
        let shares = Shares { taken: taken_mb * MIB, share, ..shares };
        assert_eq!(shares.vehicles_limit(200 * MIB), limit_mb * MIB, "{shares:?}");
    }
}

#[test]
fn the_line_gives_each_number_by_its_name() {
    let mut open = open();
    let title = &mut open.title;
    title.set(SETTING_BYTES, (350 * MIB).to_le_bytes());
    title.set(SETTING_SHARE, 0.5f32.to_le_bytes());
    title.set(VEHICLES_RATIO, 0.5f32.to_le_bytes());
    title.set(MAY_ASK_VEHICLES, [1]);
    title.set(COMING_VEHICLES, (4 * MIB).to_le_bytes());
    for k in 0..5 {
        title.set(LOADED + 4 * k, ((10 * k as u32 + 1) * MIB).to_le_bytes());
    }
    for k in 0..MIPS_CATEGORIES {
        title.set(MIPS_USED + 8 * k, (((k as u64 + 1) << 20) + (1 << 19)).to_le_bytes());
    }
    assert_eq!(
        read(&open.title).to_string(),
        "closed=- vehicles=41/30/5/3/2/1/0 places=120 tasks=88 regions=2 links=410/96/6 within=285 turn=3/24 \
         density=0.750 kinds=8/8 wanted=8 listed=20 coming=2 short_ms=1000 vehicles_mb=60.5/325.0 ratio=0.500 \
         loaded_mb=1.0/11.0/21.0/31.0/41.0 coming_mb=0.0/4.0 may_ask=1/0 over_all=0 \
         mips_mb=1.5/2.5/3.5/4.5/5.5/6.5/7.5/8.5/9.5/10.5"
    );
}

#[test]
fn every_address_is_one_the_title_reads_itself() {
    assert_aims(&[
        (SWITCH_ON, 0xA2_ECFE, 1),
        (TURN, 0xA2_ED0B, 0),
        (TURNS, 0xA2_ED11, 0),
        (TURN_PLACES, 0x310_F258, 0),
        (MOST_PLACES, 0x8A_C870, 0),
        (PLACES_KEPT, 0x8A_C85C, 0),
        (PLACES_TAKEN, 0x8A_C867, 0),
        (PLACE_POOLS[0], 0x8A_C881, 0),
        (PLACE_POOLS[1], 0x8A_C8AC, 0),
        (PLACE_POOLS[2], 0x8A_C8C7, 0),
        (PLACE_POOLS[3], 0x8A_C892, 0),
        (STOPPED, 0x310_A86F, 1),
        (FLAGS, 0x310_A878, 1),
        (MOST_VEHICLES, 0x79_CE17, 0),
        (VEHICLES, 0x79_CE32, 0),
        (TASKS, 0x310_A88B, 0),
        (ROUNDS, 0x310_A89A, 1),
        (DENSITY_PARTS[0], 0x513_F304, 0),
        (DENSITY_PARTS[1], 0x513_F30C, 0),
        (DENSITY_PARTS[2], 0x513_F314, 0),
        (DENSITY_PARTS[3], 0x513_F31C, 0),
        (DENSITY_PARTS[4], 0x513_F324, 0),
        (DENSITY_PARTS[5], 0x513_F32C, 0),
        (DENSITY_PARTS[6], 0x513_F334, 0),
        (DENSITY_PARTS[7], 0x513_F33C, 0),
        (DENSITY_PARTS[8], 0x513_F344, 0),
        (DENSITY_MOST, 0x513_F34C, 0),
        (ZONES, 0x310_8BB2, 0),
        (ZONE_FLAGS, 0x310_8BC0, 1),
        (ROADS_READY, 0x310_FAAB, 1),
        (ROADS_SHUT, 0x310_FAC4, 1),
        (ROADS, 0x310_FBAE, 0),
        (LINKS_FOUND, 0x311_0945, 0),
        (LINKS_KEPT, 0x311_13D6, 1),
        (LINKS_ASIDE, 0x310_FC84, 1),
        (LINKS_WITHIN, 0x310_FBCF, 0),
        (EVENT, 0x35E_F573, 0),
        (EVENT_LISTS[0].0, 0x35E_F598, 0),
        (EVENT_LISTS[0].1, 0x35E_F58C, 0),
        (EVENT_LISTS[1].0, 0x35E_F5C7, 0),
        (EVENT_LISTS[1].1, 0x35E_F5BB, 0),
        (CLOCK_MS, 0x30F_A222, 0),
        (ENOUGH_AT_MS, 0x30F_A228, 0),
        (KINDS_LOADED, 0xA5_5757, 0),
        (KINDS_LISTED, 0xA5_5742, 0),
        (KINDS_COMING, 0x4E9_26FC, 0),
        (KINDS_WANTED, 0xA5_56D7, 0),
        (LOADED, 0x12_887D, 0),
        (LOADED + 8, 0x12_8847, 0),
        (LOADED + 12, 0x12_8854, 0),
        (LOADED + 16, 0x12_88A7, 0),
        (COMING_PEOPLE, 0x12_87F2, 0),
        (COMING_VEHICLES, 0x12_8802, 0),
        (SETTING_BYTES, 0x509_7562, 0),
        (SETTING_SHARE, 0x1D_847E, 0),
        (SETTING_TAKEN, 0x1D_8557, 0),
        (MIPS_USED, 0x4FD_51B5, 0),
        (MIPS_BUDGETS, 0x509_7555, 0),
        (VEHICLES_RATIO, 0x1D_8414, 0),
        (OVER_ALL, 0x3D_B33B, 0),
        (MAY_ASK_PEOPLE, 0x3D_B346, 0),
        (MAY_ASK_VEHICLES, 0x3D_B351, 0),
    ]);
}
