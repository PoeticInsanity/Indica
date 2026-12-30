// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::presentation::between::RecordedImage;

const EACH: usize = 32;
const TITLE: usize = 0x3240_0000;
const SIZE: usize = 0x200_0000;
const ROUNDS: usize = 25;

struct Memory {
    tables: Vec<[u64; 4]>,
    elsewhere: Vec<u64>,
}

impl Memory {
    fn new() -> Memory {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        let at = unsafe { VirtualAlloc(TITLE as _, SIZE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
        assert_eq!(at as usize, TITLE, "the place the title had its own memory at is free");
        let tables = vec![[0u64; 4]; 8_000 * EACH];
        for (at, len) in [(TITLE, SIZE), (tables.as_ptr() as usize, size_of_val(&tables[..]))] {
            crate::memory::regions::reserved(at, len, 0x2000_3000, 0x283, 0x2404, false);
        }
        Memory { tables, elsewhere: vec![0; 24 << 20] }
    }

    fn holds(&mut self, image: &RecordedImage) -> Vec<Table> {
        for (&at, bytes) in &image.memory {
            if (TITLE..TITLE + SIZE - bytes.len()).contains(&(at as usize)) {
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) };
            }
        }
        let count = image.tables.len();
        (image.tables.iter().enumerate())
            .map(|(n, table)| {
                let at = self.tables[n * 2_741 % count * EACH..].as_mut_ptr() as u64;
                let bytes = &image.memory[&table.at];
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) };
                Table { at, ..*table }
            })
            .collect()
    }

    fn is_cold(&mut self) {
        self.elsewhere.iter_mut().step_by(8).for_each(|word| *word += 1);
    }
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e3
}

fn drawn_first(tables: &[Table]) -> (Vec<Patch>, Last) {
    let seen = named_in(tables).unwrap();
    Read { tables: &[], copied: &[], told: &[], over: [&[]; 2], filled: &[] }
        .image(|image| further_on(image, &seen, HALF, 1.0, (None, None), None, None))
        .unwrap()
}

#[derive(Default, PartialEq)]
struct Found {
    told: Vec<Vec<Patch>>,
    moved: Vec<Patch>,
}

fn found_in(groups: &[Vec<Part>], last: &mut Last) -> (Found, [f64; 2]) {
    let (mut found, mut own, mut told, mut seens) = (Found::default(), None, Vec::<Patch>::new(), Vec::new());
    let since = Instant::now();
    for parts in groups {
        let seen = joined(parts).unwrap();
        let read = Read { tables: &[], copied: &[], told: &told, over: [&[]; 2], filled: &[] };
        let patches = match read.image(|image| after(image, &seen, last, &mut own)) {
            Err(between::Why::NoCamera) => Vec::new(),
            patches => patches.unwrap(),
        };
        told.extend_from_slice(&patches);
        told.sort_unstable_by_key(|patch| patch.at);
        found.told.push(patches);
        seens.push(Part::Read(seen));
    }
    let telling = ms(since);
    let since = Instant::now();
    let seen = joined(&seens).unwrap();
    let read = Read { tables: &[], copied: &[], told: &told, over: [&[]; 2], filled: &[] };
    found.moved = read.image(|image| further_on(image, &seen, HALF, HALF, (own.as_ref(), None), None, None)).unwrap().0;
    (found, [telling, ms(since)])
}

fn median(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    all[all.len() / 2]
}

#[test]
#[ignore = "reads recorded images from the folder in COROQ_BETWEEN_IMAGES"]
fn a_recorded_image_moves_alike_with_its_tables_read_as_its_lists_close() {
    let mut memory = Memory::new();
    let images = [10, 11, 12].map(crate::presentation::between::recorded_for_test);
    for two in images.windows(2) {
        for (groups, lists) in [(1, 1), (1, 40), (6, 7), (24, 3)] {
            let mut spent = [const { Vec::new() }; 5];
            for _ in 0..ROUNDS {
                let tables = memory.holds(&two[0]);
                let (first, mut last) = drawn_first(&tables);
                let (again, mut last_again) = drawn_first(&tables);
                assert!(first == again && first.len() > 1_000);
                let tables = memory.holds(&two[1]);
                let of = |tables: &[Table], many: usize| tables.chunks(tables.len().div_ceil(many)).map(<[Table]>::to_vec).collect::<Vec<_>>();
                let sent = of(&tables, groups);
                let since = Instant::now();
                let closed: Vec<Vec<Part>> =
                    sent.iter().map(|tables| of(tables, lists).iter().map(|list| Part::Read(named_in(list).unwrap())).collect()).collect();
                spent[4].push(ms(since));
                let once_sent: Vec<Vec<Part>> = sent.iter().map(|tables| vec![Part::Unread(tables.clone())]).collect();
                memory.is_cold();
                let (former, times) = found_in(&once_sent, &mut last);
                memory.is_cold();
                let (now, times_now) = found_in(&closed, &mut last_again);
                assert!(now == former, "{groups} groups of {lists} lists move something else");
                assert!(former.moved.len() > 1_000 && former.told.iter().map(Vec::len).sum::<usize>() > 50);
                times.into_iter().chain(times_now).zip(&mut spent).for_each(|(time, spent)| spent.push(time));
            }
            let [told, moved, told_now, moved_now, closed] = spent.map(median);
            println!(
                "{groups} groups of {lists} lists: told in {told:.2} ms, then {told_now:.2}; moved in {moved:.2} ms, then {moved_now:.2}; \
                 {closed:.2} ms to read the tables as the lists close"
            );
        }
    }
}

#[test]
#[ignore = "reads recorded images from the folder in COROQ_BETWEEN_IMAGES, with COROQ_MIDDLE_IMAGE_READ_ONCE=1"]
fn a_recorded_image_is_placed_again_from_what_it_read_once() {
    let mut memory = Memory::new();
    for image in [10, 11, 12].map(crate::presentation::between::recorded_for_test) {
        let tables = memory.holds(&image);
        let (seen, mut spent) = (named_in(&tables).unwrap(), [const { Vec::new() }; 8]);
        let mut placed = |kept: &RefCell<Kept>, n: usize| {
            memory.is_cold();
            let (reading, since) = (std::cell::Cell::new(0.0), Instant::now());
            let read = Read { tables: &[], copied: &[], told: &[], over: [&[]; 2], filled: &[] };
            let all = |asked: &[(u64, usize)], to: &mut [u8]| {
                let since = Instant::now();
                let read = kept.borrow_mut().reads(asked, to, |asked, to| read.all(asked, to));
                reading.set(reading.get() + ms(since));
                read
            };
            let lends = |asked: &[(u64, usize)]| {
                let since = Instant::now();
                let lent = kept.borrow_mut().bytes(asked, |asked, to| read.all(asked, to));
                reading.set(reading.get() + ms(since));
                lent
            };
            let lent = kept.borrow().lends();
            let lends = if lent { Some(&lends as _) } else { None };
            let image = Image { tables: &[], blocks: &[], read_tables: &read_tables, read_all: &all, lends };
            let (patches, _) = further_on(&image, &seen, HALF, 1.0, (None, None), None, None).unwrap();
            [reading.get(), ms(since) - reading.get()].into_iter().zip(&mut spent[n..]).for_each(|(time, spent)| spent.push(time));
            patches
        };
        let mut places = [0; 2];
        for _ in 0..ROUNDS {
            let [as_before, nothing_twice] = [(false, 0), (true, 4)].map(|(on, n)| {
                room::nothing_twice_for_test(on, || {
                    let first = RefCell::new(Kept::wanted());
                    let once = placed(&first, n);
                    assert!(once == placed(&RefCell::new(first.into_inner().again()), n + 2));
                    once
                })
            });
            assert!(as_before == nothing_twice, "what is lent moves something else");
            places = [as_before.len(), as_before.iter().map(|patch| patch.now.len()).sum()];
        }
        let spent = spent.map(median);
        for (how, spent) in ["as before", "with nothing twice"].into_iter().zip(spent.chunks_exact(4)) {
            println!(
                "{places:?} places and bytes, {how}: read in {:.2} ms and moved in {:.2}, then in {:.2} and {:.2} from what was read once",
                spent[0], spent[1], spent[2], spent[3]
            );
        }
    }
}
