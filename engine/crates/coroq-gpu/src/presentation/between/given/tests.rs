// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use super::super::Table;
use super::*;
use crate::submission::descriptor::create_cbv;

const OTHER: u32 = 1_234;
const CARDS: u32 = 282;
const LIGHTS: u32 = 711;
const BONES: u32 = 5;
const FIRST: u64 = 1 << 41;

fn layout(views: &[(u32, u32)], constants: &[(u32, u32)]) -> Vec<u32> {
    let head = [0, 0, (views.len() as u32) << 24, (constants.len() as u32) << 24, 0, 0];
    head.into_iter().chain(views.iter().chain(constants).map(|&(entry, name)| entry << 16 | name)).collect()
}

fn one_table_at_a_time(tables: &[Table], read: &dyn Fn(&[(u64, usize)], &mut [u8]) -> bool) -> Seen {
    let mut wanted = HashMap::new();
    let (mut known, mut once, mut seen, mut bytes) = (HashSet::new(), HashSet::new(), Seen::default(), Vec::new());
    for table in tables.iter().filter(|table| known.insert(table.at)) {
        let shape = match table.described {
            Described::None => continue,
            Described::Transient(layout) => (0, layout),
            Described::Persistent(index) => (1, index.into()),
        };
        let (len, entries): &(usize, Vec<_>) = wanted.entry(shape).or_insert_with(|| {
            let mut entries = Vec::new();
            tablefill::names(table.described, |entry, class, name| {
                if super::wanted(class, name) {
                    entries.push((entry as usize * RECORD, class, name));
                }
            });
            (entries.iter().map(|(from, ..)| from + RECORD).max().unwrap_or(0), entries)
        });
        bytes.resize(*len, 0);
        assert!(entries.is_empty() || read(&[(table.at, *len)], &mut bytes));
        let block = |from: usize| block(&bytes, from);
        let camera = entries.iter().find(|&&(_, class, name)| (class, name) == (CBV, camera::BLOCK));
        let camera = camera.and_then(|&(from, ..)| block(from)).map_or(0, |block| block.at);
        for &(from, class, name) in entries {
            let Some(block) = block(from).filter(|block| once.insert((class, name, block.at))) else { continue };
            let of = match name {
                _ if class == CBV => &mut seen.constants,
                CARDS => &mut seen.objects,
                _ => &mut seen.views,
            };
            of.push((name, block, camera));
        }
    }
    seen
}

fn read(asked: &[(u64, usize)], mut to: &mut [u8]) -> bool {
    for &(at, len) in asked {
        let (part, rest) = std::mem::take(&mut to).split_at_mut(len);
        part.copy_from_slice(unsafe { std::slice::from_raw_parts(at as *const u8, len) });
        to = rest;
    }
    to.is_empty()
}

fn seen(tables: &[Table], read_tables: &dyn Fn(&[(u64, usize)], &mut [u8]) -> bool) -> Result<Seen, Why> {
    Image { tables, blocks: &[], read_tables, read_all: &|_, _| unreachable!("only the tables are read"), lends: None }.seen()
}

#[test]
fn the_tables_read_together_give_what_each_gives_alone() {
    let layouts = [
        layout(&[(0, OTHER), (1, CARDS), (40, LIGHTS)], &[(2, camera::BLOCK), (9, 90), (20, blur::BLOCK)]),
        layout(&[(90, CARDS), (3, CARDS)], &[(91, 78), (4, camera::BLOCK), (0, OTHER)]),
        layout(&[(0, OTHER)], &[(1, OTHER)]),
        layout(&[(7, CARDS)], &[]),
        layout(&[], &[]),
    ];
    let mut memory = vec![[0u64; 4]; 300 * 100];
    let mut next = 0x9E37_79B9_u64;
    let mut random = |among: u64| {
        next = next.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        (next >> 33) % among
    };
    for n in 0..memory.len() {
        if n >= 100 && random(8) != 0 {
            memory[n] = memory[n - 100];
        } else if random(8) != 0 {
            let at = if random(16) == 0 { 0 } else { FIRST + 0x100 * random(700) };
            create_cbv(std::ptr::null_mut(), &[at as u32, (at >> 32) as u32, 0x200, 0], memory[n].as_mut_ptr() as u64);
        }
    }
    let of = |layout: usize| Described::Transient(layouts[layout].as_ptr() as u64);
    let mut tables: Vec<Table> = memory
        .chunks_exact(100)
        .map(|table| Table { at: table.as_ptr() as u64, described: if random(20) == 0 { Described::None } else { of(random(5) as usize) } })
        .collect();
    tables.extend_from_within(100..130);

    let pieces = std::cell::RefCell::new(Vec::new());
    let together = seen(&tables, &|asked, to| {
        pieces.borrow_mut().extend_from_slice(asked);
        read(asked, to)
    });
    let alone = one_table_at_a_time(&tables, &read);
    let found = [&alone.constants, &alone.objects, &alone.views].map(Vec::len);
    assert!(found[0] > 50 && found[1] > 50 && found[2] > 10, "{found:?}");
    assert_eq!(together.as_ref(), Ok(&alone));
    let parts: Vec<Seen> = tables.chunks(77).map(|part| seen(part, &read).expect("read")).collect();
    assert_eq!(Seen::joined(&parts), alone, "a part at a time");
    let known = |asks: u32| shape_of((0, layouts[0].as_ptr() as u64), of(0), asks);
    assert!(Rc::ptr_eq(&known(asks()), &known(asks())), "a shape is made once");
    let (first, turned) = (known(asks()), known(asks() ^ 1));
    assert!(!Rc::ptr_eq(&first, &turned), "what is asked has changed since");

    let shape = |n: usize| Shape::of(of(n));
    assert_eq!(shape(0).runs, [(RECORD, 2 * RECORD), (9 * RECORD, RECORD), (20 * RECORD, RECORD), (40 * RECORD, RECORD)]);
    assert_eq!(shape(1).runs, [(3 * RECORD, 2 * RECORD), (90 * RECORD, 2 * RECORD)]);
    assert_eq!((shape(0).len, shape(0).camera), (5 * RECORD, Some(RECORD)));
    assert!(shape(2).runs.is_empty() && shape(4).runs.is_empty());
    let pieces = pieces.into_inner();
    let read: HashSet<_> = pieces.iter().collect();
    assert_eq!(read.len(), pieces.len(), "no table is read twice");
}

#[test]
fn tables_read_where_others_were_give_what_they_give_alone() {
    let layout = layout(&[(0, CARDS), (3, OTHER)], &[(1, camera::BLOCK)]);
    let many = |first: u64, tables: usize| {
        let mut memory = vec![[[0u64; 4]; 4]; tables];
        for (n, slot) in memory.as_flattened_mut().iter_mut().enumerate() {
            let at = first + 0x100 * n as u64;
            create_cbv(std::ptr::null_mut(), &[at as u32, (at >> 32) as u32, 0x200, 0], slot.as_mut_ptr() as u64);
        }
        memory
    };
    let told = |memory: &[[[u64; 4]; 4]]| {
        let described = Described::Transient(layout.as_ptr() as u64);
        memory.iter().map(|table| Table { at: table.as_ptr() as u64, described }).collect::<Vec<_>>()
    };
    let (large, small, larger) = (many(FIRST, 500), many(FIRST * 2, 3), many(FIRST * 3, 20_000));
    let each = |on: bool| {
        bytes::with(on, || {
            let first = [&large, &small].map(|memory| seen(&told(memory), &read));
            let torn = seen(&told(&large), &|_, to| {
                to.fill(0xA5);
                false
            });
            (first, torn, [&small, &larger, &small, &Vec::new()].map(|memory| seen(&told(memory), &read)))
        })
    };
    let (apart, together) = (each(false), each(true));
    assert_eq!(together, apart);
    assert_eq!(apart.1, Err(Why::Unread));
    assert_eq!(apart.2[0], apart.0[1]);
    let objects = |seen: &Result<Seen, Why>| seen.as_ref().map_or(0, |seen| seen.objects.len());
    assert_eq!([&apart.0[0], &apart.2[0], &apart.2[1], &apart.2[3]].map(objects), [500, 3, 20_000, 0]);
}

#[test]
#[ignore = "times what the tables of an image take, read into new memory or where the last ones were"]
fn what_the_tables_of_an_image_take() {
    let layout = layout(&[(0, OTHER), (5, CARDS)], &[(1, camera::BLOCK)]);
    let mut memory = vec![[[0u64; 4]; 8]; 13_800];
    for (n, slot) in memory.as_flattened_mut().iter_mut().enumerate() {
        let at = FIRST + 0x100 * (n as u64 / 24);
        create_cbv(std::ptr::null_mut(), &[at as u32, (at >> 32) as u32, 0x200, 0], slot.as_mut_ptr() as u64);
    }
    let described = Described::Transient(layout.as_ptr() as u64);
    let tables: Vec<_> = memory.iter().map(|table| Table { at: table.as_ptr() as u64, described }).collect();
    let mut times = [const { Vec::new() }; 2];
    for n in 0..400 {
        let since = Instant::now();
        bytes::with(n % 2 == 1, || std::hint::black_box(seen(&tables, &read).expect("read")));
        times[n % 2].push(since.elapsed().as_secs_f64() * 1e3);
    }
    let [apart, together] = times.map(|mut times| {
        times.sort_by(f64::total_cmp);
        [times[20], times[100]]
    });
    println!("ms, the twentieth best and the middle one of 200: new memory {apart:.3?}, where the last ones were {together:.3?}");
}

#[test]
fn a_table_that_cannot_be_read_is_told() {
    let layout = layout(&[(0, CARDS)], &[]);
    let table = [[0u64; 4]; 1];
    let tables = [Table { at: table.as_ptr() as u64, described: Described::Transient(layout.as_ptr() as u64) }];
    assert_eq!(seen(&tables, &|_, _| false), Err(Why::Unread));
    assert_eq!(seen(&tables, &read), Ok(Seen::default()));
    assert_eq!(seen(&[], &read), Ok(Seen::default()));
}

#[test]
fn strands_of_hair_are_told_apart_from_the_objects_and_may_stay_behind() {
    let layout = layout(&[(0, CARDS), (3, strands::NAME)], &[(4, camera::BLOCK)]);
    let mut table = [[0u64; 4]; 5];
    let at = |n: usize| FIRST + 0x1000 * n as u64;
    for (n, record) in table.iter_mut().enumerate() {
        create_cbv(std::ptr::null_mut(), &[at(n) as u32, (at(n) >> 32) as u32, 0x200, 0], record.as_mut_ptr() as u64);
    }
    let tables = [Table { at: table.as_ptr() as u64, described: Described::Transient(layout.as_ptr() as u64) }];
    let seen = seen(&tables, &read).expect("read");
    let places = |given: &[Given]| given.iter().map(|(name, block, _)| (*name, block.at)).collect::<Vec<_>>();
    assert_eq!(places(&seen.strands), [(strands::NAME, at(3))]);
    assert_eq!(places(&seen.objects), [(CARDS, at(0))]);
    assert_eq!(Seen::joined([&seen, &seen]), seen);
    assert_eq!(seen.number_beside_the_camera(&(at(3)..at(3) + 1)), Some(strands::NAME));
}

#[test]
fn a_layout_written_anew_is_read_anew() {
    let mut layout = layout(&[(0, CARDS)], &[(2, camera::BLOCK)]);
    let mut table = [[0u64; 4]; 3];
    let at = |n: usize| FIRST + 0x1000 * n as u64;
    for (n, record) in table.iter_mut().enumerate() {
        create_cbv(std::ptr::null_mut(), &[at(n) as u32, (at(n) >> 32) as u32, 0x200, 0], record.as_mut_ptr() as u64);
    }
    let mut objects = |view: u32| {
        layout[6] = view;
        let tables = [Table { at: table.as_ptr() as u64, described: Described::Transient(layout.as_ptr() as u64) }];
        seen(&tables, &read).expect("read").objects.into_iter().map(|(_, block, _)| block.at).collect::<Vec<_>>()
    };
    assert_eq!([CARDS, 1 << 16 | CARDS, 1 << 16 | OTHER, CARDS].map(&mut objects), [vec![at(0)], vec![at(1)], vec![], vec![at(0)]]);
}

fn at(n: u64) -> u64 {
    FIRST + 0x1000 * n
}

fn record(n: u64, len: u32) -> [u64; 4] {
    let mut record = [0u64; 4];
    create_cbv(std::ptr::null_mut(), &[at(n) as u32, (at(n) >> 32) as u32, len, 0], record.as_mut_ptr() as u64);
    record
}

#[test]
fn the_angles_beside_wheels_are_told_with_the_wheels_they_turn() {
    let wheels = layout(&[(0, instances::BOTH), (3, instances::TURNS)], &[(2, camera::BLOCK)]);
    let others = layout(&[(0, OTHER), (3, instances::TURNS)], &[(2, camera::BLOCK)]);
    let (camera, none) = (record(9, 0x200), [0; 4]);
    let given = [
        (&wheels, [record(1, 0x200), none, camera, record(2, 0x10)]),
        (&wheels, [record(1, 0x200), none, camera, record(2, 0x10)]),
        (&wheels, [record(3, 0x500), none, camera, record(4, 0x28)]),
        (&wheels, [record(5, 0x80), none, camera, none]),
        (&others, [record(6, 0x80), none, camera, record(7, 0x10)]),
    ];
    let table = |(layout, records): &(&Vec<u32>, [[u64; 4]; 4])| Table {
        at: records.as_ptr() as u64,
        described: Described::Transient(layout.as_ptr() as u64),
    };
    let mut seen = seen(&given.iter().map(table).collect::<Vec<_>>(), &read).expect("read");
    let of = |n: u64, len: u32, wheels: u64| (instances::TURNS, Block { at: at(n), len }, at(wheels));
    assert_eq!(seen.turns, [of(2, 0x10, 1), of(4, 0x28, 3)]);
    assert_eq!(seen.instances.iter().map(|(_, block, _)| block.at).collect::<Vec<_>>(), [1, 3, 5].map(at));
    assert_eq!(Seen::joined([&seen, &seen]), seen);
    seen.only_instances_in(|from, _| from < at(4));
    assert_eq!(seen.turns, [of(2, 0x10, 1)]);
}

#[test]
fn things_drawn_together_are_told_with_where_they_were() {
    let alone = layout(&[(0, instances::NOW)], &[(2, camera::BLOCK)]);
    let moving = layout(&[(0, instances::NOW), (1, instances::BEFORE)], &[(2, camera::BLOCK)]);
    let wheels = layout(&[(0, instances::BOTH)], &[(2, camera::BLOCK)]);
    let camera = record(9, 0x200);
    let given = [
        (&alone, [record(1, 0x200), record(2, 0x200), camera]),
        (&moving, [record(1, 0x200), record(2, 0x200), camera]),
        (&moving, [record(3, 0x200), record(3, 0x200), camera]),
        (&moving, [record(4, 0x200), record(5, 0x100), camera]),
        (&moving, [record(6, 0x200), [0; 4], camera]),
        (&wheels, [record(7, 0x180), [0; 4], camera]),
        (&moving, [record(8, 0x200), record(8, 0x200), camera]),
        (&moving, [record(8, 0x200), record(6, 0x200), camera]),
        (&alone, [record(10, 0x440), record(2, 0x200), camera]),
    ];
    let table = |(layout, records): &(&Vec<u32>, [[u64; 4]; 3])| Table {
        at: records.as_ptr() as u64,
        described: Described::Transient(layout.as_ptr() as u64),
    };
    let mut seen = seen(&given.iter().map(table).collect::<Vec<_>>(), &read).expect("read");
    let block = |n: u64, len: u32| Block { at: at(n), len };
    let [first, wheel, last] =
        [(instances::NOW, block(1, 0x200), at(2)), (instances::BOTH, block(7, 0x180), at(9)), (instances::NOW, block(8, 0x200), at(6))];
    assert_eq!(seen.instances, [first, wheel, last]);
    let lone = |n: u64| (instances::NOW, block(n, 0x200), 0);
    assert_eq!(seen.alone, [1, 3, 4, 6, 8].map(lone), "a lot with no place before is told apart, a long one not at all");
    assert!(seen.objects.is_empty() && seen.views.is_empty());
    assert_eq!(Seen::joined([&seen, &seen]), seen);
    assert_eq!(seen.number_beside_the_camera(&(at(7)..at(7) + 1)), Some(instances::BOTH));
    seen.only_instances_in(|from, len| from + len <= at(6) || from == at(7));
    assert_eq!(seen.instances, [first, wheel], "both of its places are in the heap, or it is left alone");
    assert_eq!(seen.alone, [1, 3, 4].map(lone));
}

#[test]
fn only_what_is_not_the_camera_nor_an_object_may_stay_behind() {
    let given = |name: u32, at: u64, len: u32| (name, Block { at, len }, 0);
    let seen = Seen {
        constants: vec![given(8, 100, 80), given(camera::BLOCK, 200, 480), given(90, 700, 64)],
        views: vec![given(LIGHTS, 1000, 112)],
        objects: vec![given(CARDS, 1200, 128), given(CARDS, 740, 128)],
        bodies: vec![given(BONES, 2000, 480)],
        ..Seen::default()
    };
    let number = |from: u64, to: u64| seen.number_beside_the_camera(&(from..to));
    assert_eq!([(90, 100), (100, 104), (176, 180), (180, 200), (176, 204)].map(|(from, to)| number(from, to)), [None, Some(8), Some(8), None, None]);
    assert_eq!([(200, 204), (676, 680), (700, 740), (736, 744)].map(|(from, to)| number(from, to)), [None, None, Some(90), None]);
    assert_eq!([(1000, 1112), (1112, 1200), (1324, 1330)].map(|(from, to)| number(from, to)), [Some(LIGHTS), None, None]);
    assert_eq!(number(2048, 2096), Some(BONES));
}

#[test]
#[ignore = "reads recorded images from the folder in COROQ_BETWEEN_IMAGES"]
fn the_tables_of_a_recorded_image_are_read_in_less_time() {
    const EACH: usize = 32;
    const GROUPS: usize = 24;
    let image = camera::tests::recorded::load(12);
    let count = image.tables.len();
    let mut memory = vec![[0u64; 4]; count * EACH];
    crate::memory::regions::reserved(memory.as_ptr() as usize, size_of_val(&memory[..]), 0x2000_3000, 0x283, 0x2404, false);
    let mut elsewhere = vec![0u64; 24 << 20];
    for (order, step) in [("one behind the other", 1), ("in any order", 2_741)] {
        let tables: Vec<Table> = (image.tables.iter().enumerate())
            .map(|(n, table)| {
                let at = memory[n * step % count * EACH..].as_mut_ptr() as u64;
                let bytes = &image.memory[&table.at];
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) };
                Table { at, ..*table }
            })
            .collect();
        let read = crate::host::middle::read_tables;
        let whole = one_table_at_a_time(&tables, &read);
        let in_groups = || tables.chunks(count.div_ceil(GROUPS)).map(|group| seen(group, &read).unwrap()).collect::<Vec<_>>();
        let groups = in_groups();
        assert_eq!(seen(&tables, &read).as_ref(), Ok(&whole));
        assert_eq!(Seen::joined(&groups), whole);
        let ways: [&dyn Fn() -> usize; 4] = [
            &|| one_table_at_a_time(&tables, &read).objects.len(),
            &|| seen(&tables, &read).unwrap().objects.len(),
            &|| in_groups().len(),
            &|| Seen::joined(&groups).objects.len(),
        ];
        let mut spent = [const { Vec::new() }; 4];
        for _ in 0..40 {
            for (way, spent) in ways.iter().zip(&mut spent) {
                elsewhere.iter_mut().step_by(8).for_each(|word| *word += 1);
                let start = Instant::now();
                let found = way();
                spent.push(start.elapsed().as_secs_f64() * 1e3);
                assert_ne!(found, 0);
            }
        }
        let [alone, together, apart, joined] = spent.map(|mut spent| {
            spent.sort_by(f64::total_cmp);
            spent[spent.len() / 2]
        });
        println!(
            "{count} tables {order}: {alone:.2} ms each alone, {together:.2} ms together, {apart:.2} ms in {GROUPS} groups and \
             {joined:.2} ms to join them"
        );
    }
}
