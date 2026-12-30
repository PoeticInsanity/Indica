// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use super::super::READY;
use super::*;
use crate::hooks::title_image::{self, Roomy, aims_at, assert_holds, jump, write};

const FIRST: usize = 0x760_E158;
const NEXT: usize = 0x760_E168;
const FRAME: usize = 0xA94_37AC;
const TEXTURES: usize = 0xA94_3AA8;
const TEXTURES_OF_A_KIND: usize = 0x75D_E4A0;
const GIVES_BACK: usize = 0x4FB_0330;
const CREATES: usize = 0x4F9_66A0;
const SETS_A_PARAMETER: usize = 0x4F9_6890;
const SETS_A_TEXTURE: usize = 0x4F6_69B0;
const SETS_THE_TEXTURES: usize = 0x249_A790;
const KINDS: usize = 0x61E_DA10;
const CODE: [(usize, usize); 15] = [
    (TAKE, 0x1B0),
    (GIVES_BACK, 0x50),
    (0x4FB_0200, 0x123),
    (CREATES, 0x198),
    (SETS_A_PARAMETER, 0x17F),
    (0x4F9_6A10, 0x15),
    (0x4F9_6840, 0x37),
    (0x4F9_6880, 0xF),
    (SETS_THE_TEXTURES, 0x1B3),
    (SETS_A_TEXTURE, 0x102),
    (0x564_7140, 0x4E),
    (MAKES_THE_HEAP, 0x78),
    (0x552_0620, 0x6F),
    (0x1D2_C900, 0x50),
    (KINDS, 60),
];
const ALLOCATES: usize = 0x4F9_7130;
const FREES: usize = 0x4D9_C130;
const COPIES: usize = 0x5F4_0560;
const SETS: usize = 0x5F4_0580;

const MAKES_A_FRAME: [u8; 4] = [0x48, 0x83, 0xEC, 0x28];
const LEAVES_IT: [u8; 5] = [0x48, 0x83, 0xC4, 0x28, 0xC3];

const OUTSIDE: usize = 0x2000_0000 - 4;
const PAGE: usize = 0x1000;
const AROUND: usize = 0x2_0000;
const MARK: u8 = 0xA5;
const SIZES: [u16; 20] = [16, 48, 64, 112, 144, 192, 224, 256, 272, 288, 304, 320, 336, 352, 384, 400, 496, 512, 672, 2064];
const PARAMETERS: usize = 12;
const TEXTURES_HERE: usize = 0x1000;

thread_local! {
    static HERE: Cell<Option<&'static Spare>> = const { Cell::new(None) };
    static MAP_HERE: Cell<usize> = const { Cell::new(0) };
    static HELD: RefCell<Vec<Box<[u128]>>> = const { RefCell::new(Vec::new()) };
}

extern "system" fn constants_here(out: *mut [usize; 2], bytes: usize) -> usize {
    HERE.get().expect("placed").constants(out, bytes)
}

extern "system" fn table_here(out: *mut [usize; 2], bytes: usize) -> usize {
    HERE.get().expect("placed").table(out, bytes)
}

extern "system" fn heap_here(first: usize, bytes: usize) {
    HERE.get().expect("placed").made(first, bytes);
}

const HOOKS: Hooks = Hooks { constants: constants_here, table: table_here, heap: heap_here };

extern "system" fn allocates(bytes: usize) -> usize {
    let map = MAP_HERE.replace(0);
    if map != 0 {
        return map;
    }
    let mut block = vec![0u128; bytes.div_ceil(16).max(1)].into_boxed_slice();
    let at = block.as_mut_ptr() as usize;
    HELD.with_borrow_mut(|held| held.push(block));
    at
}

extern "system" fn copies(to: *mut u8, from: *const u8, bytes: usize) -> *mut u8 {
    unsafe { std::ptr::copy(from, to, bytes) };
    to
}

extern "system" fn sets(to: *mut u8, value: u8, bytes: usize) -> *mut u8 {
    unsafe { std::ptr::write_bytes(to, value, bytes) };
    to
}

fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % most
    }

    fn size(&mut self) -> usize {
        usize::from(SIZES[self.below(SIZES.len())])
    }
}

struct Title {
    base: usize,
    memory: Roomy,
    map: usize,
    bytes: usize,
    spare: Option<&'static Spare>,
}

unsafe impl Sync for Title {}

impl Title {
    fn new(bytes: usize, set_aside: bool) -> Option<Self> {
        let data = [MAP, READY, FRAME, TEXTURES, TEXTURES_OF_A_KIND, ALLOCATES, FREES, COPIES, SETS];
        let calls = [ASKS_FOR_THE_HEAP.0, ASK_FOR_CONSTANTS[0].0, ASK_FOR_A_TABLE[1].0, ASK_FOR_A_TABLE[2].0];
        let code: Vec<_> = CODE.into_iter().chain([(ASKS_FOR_THE_HEAP.0, 5)]).collect();
        let base = title_image::with_code(&code, &data.into_iter().chain(calls).collect::<Vec<_>>())?;
        for (at, to) in [
            (ALLOCATES, allocates as *const () as usize),
            (COPIES, copies as *const () as usize),
            (SETS, sets as *const () as usize),
        ] {
            jump(base + at, to);
        }
        write(base + FREES, &[0xC3]);
        write(base + FRAME, &10u32.to_le_bytes());
        for kind in 0..256 {
            write(base + TEXTURES_OF_A_KIND + 4 * kind, &(kind as u32).to_le_bytes());
        }
        let spare = set_aside.then(|| {
            let spare: &'static Spare = Box::leak(Box::new(Spare::of(base)));
            HERE.set(Some(spare));
            unsafe { place(base, &HOOKS) }.expect("placed");
            spare
        });
        let mut memory = title_image::roomy(AROUND + bytes + AROUND);
        memory.fill(MARK);
        let map_bytes = bytes / (8 * UNIT);
        let near = 2 * PAGE + map_bytes.next_multiple_of(PAGE);
        let far = PAGE + OUTSIDE + 4 - PAGE..PAGE + OUTSIDE + 4 + PAGE;
        let map = title_image::with_pages(far.end, &[0..near, far.clone()]);
        for guard in [0..PAGE, PAGE + map_bytes..near, far] {
            unsafe { std::ptr::write_bytes((map + guard.start) as *mut u8, MARK, guard.len()) };
        }
        let title = Title { base, memory, map: map + PAGE, bytes, spare };
        MAP_HERE.set(title.map);
        let asks = base + ASKS_FOR_THE_HEAP.0;
        write(asks - MAKES_A_FRAME.len(), &MAKES_A_FRAME);
        write(asks + 5, &LEAVES_IT);
        let make: Make = unsafe { std::mem::transmute(asks - MAKES_A_FRAME.len()) };
        make(title.first(), bytes);
        assert_eq!(read::<usize>(base + FIRST), title.first());
        assert_eq!(read::<usize>(base + MAP), title.map);
        assert_eq!(read::<u8>(base + READY), 1);
        Some(title)
    }

    fn first(&self) -> usize {
        self.memory.as_ptr() as usize + AROUND
    }

    fn units(&self) -> usize {
        read::<u32>(self.base + UNITS) as usize
    }

    fn behind(&self) -> usize {
        self.first() + UNIT * self.units()
    }

    fn next(&self) -> u32 {
        read(self.base + NEXT)
    }

    fn words(&self) -> Vec<u32> {
        (0..self.bytes / (UNIT * UNITS_OF_A_WORD)).map(|k| read(self.map + 4 * k)).collect()
    }

    fn free(&self, unit: usize) -> bool {
        read::<u32>(self.map + 4 * (unit / UNITS_OF_A_WORD)) >> (unit % UNITS_OF_A_WORD) & 1 == 1
    }

    fn take(&self, bytes: usize) -> usize {
        let mut out = [0usize; 2];
        let take: Take = match self.spare {
            Some(_) => constants_here,
            None => unsafe { std::mem::transmute::<usize, Take>(self.base + TAKE) },
        };
        let at = take(&mut out, bytes);
        assert_eq!(out, [at, 0]);
        at
    }

    fn give_back(&self, (at, bytes): (usize, usize)) {
        let give_back: extern "system" fn(usize, usize, usize) = unsafe { std::mem::transmute(self.base + GIVES_BACK) };
        give_back(at, bytes, UNIT);
    }

    fn nothing_is_written_outside(&self) {
        let marked =
            |at: usize, len: usize| unsafe { std::slice::from_raw_parts(at as *const u8, len) }.iter().all(|&b| b == MARK);
        assert!(marked(self.first() - AROUND, AROUND), "before the heap");
        assert!(marked(self.first() + self.bytes, AROUND), "behind the heap");
        let end = self.map + self.bytes / (8 * UNIT);
        assert!(marked(self.map - PAGE, PAGE), "before the map");
        assert!(marked(end, (end.next_multiple_of(PAGE) - end) + PAGE), "behind the map");
        assert!(marked(self.map + OUTSIDE + 4 - PAGE, 2 * PAGE), "512 MB further than the map");
    }
}

fn fills(title: &Title, dice: &mut Dice) -> (Vec<(usize, usize)>, usize) {
    let mut taken = Vec::new();
    loop {
        let bytes = dice.size();
        let at = title.take(bytes);
        if !(title.first()..title.behind()).contains(&at) {
            return (taken, bytes);
        }
        taken.push((at, bytes));
    }
}

#[test]
fn the_title_alone_writes_outside_its_heap_once_it_is_full() {
    let Some(title) = Title::new(1 << 20, false) else { return };
    assert_eq!(title.units(), (1 << 20) / UNIT);
    title.nothing_is_written_outside();
    let (taken, bytes) = fills(&title, &mut Dice(5));
    assert!(taken.len() > 2000 && bytes > 16);
    assert_eq!(title.take(bytes), title.first() - UNIT);
    let before: u32 = u32::from_le_bytes([MARK; 4]);
    assert_eq!(read::<u32>(title.map + OUTSIDE), before & 0x7FFF_FFFF);
}

#[test]
fn a_block_that_finds_no_room_changes_nothing_in_the_heap_and_goes_behind_it() {
    let bytes = (1 << 20) + SET_ASIDE;
    let (Some(alone), Some(title)) = (Title::new(1 << 20, false), Title::new(bytes, true)) else { return };
    assert_eq!([title.units(), read::<u32>(title.base + WORDS) as usize], [alone.units(), alone.units() / UNITS_OF_A_WORD]);
    let ((expected, _), (mut taken, refused)) = (fills(&alone, &mut Dice(5)), fills(&title, &mut Dice(5)));
    let places = |title: &Title, taken: &[(usize, usize)]| -> Vec<_> {
        taken.iter().map(|&(at, bytes)| (at - title.first(), bytes)).collect()
    };
    assert_eq!(places(&title, &taken), places(&alone, &expected));
    let spare = title.spare.expect("placed");
    assert_eq!(spare.look(), 1);
    let (words, next) = (title.words(), title.next());
    for k in 1..=3 {
        assert_eq!(title.take(refused), title.behind() + k * refused);
        assert_eq!(spare.look(), 1 + k as u64);
    }
    assert_eq!((title.words(), title.next()), (words, next));
    title.nothing_is_written_outside();

    let mut dice = Dice(77);
    let mut inside: HashMap<usize, usize> = HashMap::new();
    let mut behind = Vec::new();
    let units = |(at, bytes): (usize, usize)| (at - title.first()) / UNIT..(at - title.first()) / UNIT + bytes.div_ceil(UNIT);
    taken.iter().flat_map(|&block| units(block)).for_each(|unit| assert_eq!(inside.insert(unit, 0), None));
    for turn in 1..60_000 {
        if turn % 64 == 0 {
            spare.look();
        }
        if dice.below(100) < 52 {
            let bytes = if dice.below(40) == 0 { 1 + dice.below(65_535) } else { dice.size() };
            let at = title.take(bytes);
            unsafe { std::ptr::write_bytes(at as *mut u8, turn as u8, bytes) };
            if at < title.behind() {
                units((at, bytes)).for_each(|unit| assert_eq!(inside.insert(unit, turn), None, "unit {unit} has two owners"));
                taken.push((at, bytes));
            } else {
                assert!(at + bytes <= title.behind() + FOR_CONSTANTS);
                behind.push((at, bytes));
            }
        } else if !taken.is_empty() {
            let block = taken.swap_remove(dice.below(taken.len()));
            units(block).for_each(|unit| assert!(inside.remove(&unit).is_some()));
            title.give_back(block);
            if !behind.is_empty() {
                title.give_back(behind.swap_remove(dice.below(behind.len())));
            }
        }
        if turn % 997 == 0 {
            (0..title.units()).for_each(|unit| assert_eq!(title.free(unit), !inside.contains_key(&unit), "unit {unit}"));
        }
    }
    assert!(spare.look() > 1000);
    taken.into_iter().chain(behind).for_each(|block| title.give_back(block));
    assert!(title.words().iter().all(|&word| word == u32::MAX));
    title.nothing_is_written_outside();
}

#[test]
fn blocks_as_large_as_one_refused_wait_for_the_next_look_before_they_are_searched_again() {
    let Some(title) = Title::new((1 << 20) + SET_ASIDE, true) else { return };
    let spare = title.spare.expect("placed");
    let small: Vec<_> = (0..title.units() - 1).map(|_| (title.take(UNIT), UNIT)).collect();
    assert_eq!(spare.look(), 0);
    small[100..104].iter().for_each(|&block| title.give_back(block));
    let hole = small[100].0;
    assert!(title.take(5 * UNIT) >= title.behind());
    title.give_back(small[104]);
    assert!(title.take(5 * UNIT) >= title.behind());
    assert_eq!(title.take(4 * UNIT), hole);
    title.give_back((hole, 5 * UNIT));
    assert!(title.take(6 * UNIT) >= title.behind());
    assert_eq!(spare.look(), 3);
    assert_eq!(title.take(5 * UNIT), hole);
    assert_eq!(spare.look(), 3);
    title.nothing_is_written_outside();
}

#[test]
fn threads_that_find_the_heap_full_write_nothing_outside_it() {
    let Some(title) = Title::new((1 << 20) + SET_ASIDE, true) else { return };
    let spare = title.spare.expect("placed");
    spare.filled(CROWDED);
    let owners: Vec<AtomicUsize> = (0..title.units()).map(|_| AtomicUsize::new(0)).collect();
    let units = |(at, bytes): (usize, usize)| (at - title.first()) / UNIT..(at - title.first()) / UNIT + bytes.div_ceil(UNIT);
    let gives_back = |thread: usize, block: (usize, usize)| {
        if block.0 < title.behind() {
            units(block).for_each(|unit| assert_eq!(owners[unit].swap(0, Ordering::SeqCst), thread));
        }
        title.give_back(block);
    };
    let takes = |thread: usize| {
        HERE.set(title.spare);
        let (mut dice, mut held) = (Dice(0x1234_5678_9ABC * thread as u64), Vec::new());
        for turn in 0..20_000 {
            if turn % 256 == 0 {
                spare.look();
            }
            if dice.below(100) < 53 {
                let bytes = dice.size();
                let table = dice.below(8) == 0;
                let mut out = [0; 2];
                let at = if table { table_here(&mut out, bytes) } else { constants_here(&mut out, bytes) };
                if at < title.behind() {
                    units((at, bytes)).for_each(|unit| assert_eq!(owners[unit].swap(thread, Ordering::SeqCst), 0));
                } else {
                    let ring = if table { FOR_CONSTANTS..SET_ASIDE } else { 0..FOR_CONSTANTS };
                    let from = at - title.behind();
                    assert!(ring.contains(&from) && from + bytes <= ring.end);
                }
                held.push((at, bytes));
            } else if !held.is_empty() {
                gives_back(thread, held.swap_remove(dice.below(held.len())));
            }
        }
        held
    };
    let (takes, gives_back) = (&takes, &gives_back);
    let held: Vec<_> = std::thread::scope(|threads| {
        let each: Vec<_> = (1..=8).map(|thread| (thread, threads.spawn(move || takes(thread)))).collect();
        each.into_iter().map(|(thread, taken)| (thread, taken.join().expect("a thread"))).collect()
    });
    assert!(spare.look() > 1000, "full though the threads may have run one after another");
    std::thread::scope(|threads| {
        for (thread, held) in held {
            threads.spawn(move || held.into_iter().for_each(|block| gives_back(thread, block)));
        }
    });
    assert!(title.words().iter().all(|&word| word == u32::MAX));
    title.nothing_is_written_outside();
}

struct Material {
    head: Box<[usize; 7]>,
    _what: Box<[usize; 0x200]>,
    _shader: Box<[usize; 11]>,
    sizes: Vec<u16>,
    parameters: Box<[[u16; 8]; PARAMETERS]>,
    _kinds: Box<[[u16; 12]; PARAMETERS + 1]>,
    _said: Vec<Vec<u8>>,
    _places: Vec<usize>,
    slots: Vec<u8>,
    _defaults: Vec<u8>,
    bound: Vec<usize>,
    table: usize,
}

impl Material {
    fn new(dice: &mut Dice, textures: &[[usize; 4]], kind: u8) -> Self {
        let sizes: Vec<u16> = (0..1 + dice.below(6)).map(|_| dice.size() as u16).collect();
        let mut said: Vec<Vec<u8>> =
            sizes.iter().map(|&size| (0..size).map(|_| 0x80 | dice.below(128) as u8).collect()).collect();
        let places: Vec<usize> = said.iter_mut().map(|block| block.as_mut_ptr() as usize).collect();
        let mut parameters = Box::new([[0u16; 8]; PARAMETERS]);
        let mut kinds = Box::new([[0u16; 12]; PARAMETERS + 1]);
        kinds[0][0] = 1;
        for k in 0..PARAMETERS {
            let block = dice.below(sizes.len());
            parameters[k][4] = block as u16;
            parameters[k][5] = k as u16;
            kinds[k + 1][4] = u16::from(kind);
            kinds[k + 1][5] = 1;
            kinds[k + 1][6] = 16 * dice.below(usize::from(sizes[block]) / 16) as u16;
        }
        let table = if dice.below(4) == 0 { 0 } else { dice.below(200) };
        let slots: Vec<u8> = (0..if table == 0 { 0 } else { 1 + dice.below(15) })
            .map(|_| if dice.below(6) == 0 { 0xFF } else { dice.below(table) as u8 })
            .collect();
        let defaults: Vec<u8> = slots.iter().map(|_| dice.below(256) as u8).collect();
        let bound: Vec<usize> = slots.iter().map(|_| Self::texture(dice, textures)).collect();
        let mut shader = Box::new([0usize; 11]);
        shader[0] = sizes.len() | slots.len() << 8;
        shader[1] = slots.as_ptr() as usize;
        shader[2] = defaults.as_ptr() as usize;
        shader[3] = sizes.as_ptr() as usize;
        shader[10] = parameters.as_ptr() as usize;
        let mut what = Box::new([0usize; 0x200]);
        what[0] = shader.as_ptr() as usize;
        what[0xC88 / 8] = kinds.as_ptr() as usize;
        what[0xCF8 / 8] = table << (8 * (0xCFD - 0xCF8));
        let mut head = Box::new([0usize; 7]);
        head[0] = what.as_ptr() as usize;
        head[1] = places.as_ptr() as usize;
        head[2] = bound.as_ptr() as usize;
        Material {
            head,
            _what: what,
            _shader: shader,
            sizes,
            parameters,
            _kinds: kinds,
            _said: said,
            _places: places,
            slots,
            _defaults: defaults,
            bound,
            table,
        }
    }

    fn texture(dice: &mut Dice, textures: &[[usize; 4]]) -> usize {
        if dice.below(5) == 0 { 0 } else { textures[dice.below(textures.len())].as_ptr() as usize }
    }

    fn handle(&self, k: usize) -> *mut [usize; 2] {
        (self.head[6] as *mut [usize; 2]).wrapping_add(k)
    }

    fn blocks(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let sizes = self.sizes.iter().map(|&size| usize::from(size)).chain((self.table != 0).then_some(4 * self.table));
        sizes.enumerate().map(|(k, size)| (unsafe { self.handle(k).read() }[0], size))
    }

    fn table(&self) -> Option<&[u32]> {
        let at = (self.table != 0).then(|| unsafe { self.handle(self.sizes.len()).read() }[0])?;
        Some(unsafe { std::slice::from_raw_parts(at as *const u32, self.table) })
    }

    fn is_read_by_the_card(&self, dice: &mut Dice) {
        for k in 0..self.sizes.len() + usize::from(self.table != 0) {
            unsafe { (*self.handle(k))[1] = dice.below(2) };
        }
    }
}

#[test]
fn the_title_keeps_its_tables_of_textures_apart_from_its_constants_when_the_heap_is_full() {
    let Some(title) = Title::new((1 << 19) + SET_ASIDE, true) else { return };
    let spare = title.spare.expect("placed");
    let base = title.base;
    let sizes: [u32; 15] = read(base + KINDS);
    let kind = sizes.iter().position(|&size| size == 16).expect("a kind of 16 bytes") as u8;
    let descriptors = 0x4000_0000usize;
    write(base + TEXTURES, &descriptors.to_le_bytes());
    let textures: Vec<[usize; 4]> = (0..TEXTURES_HERE).map(|k| [0, 0, 0, descriptors + 32 * k]).collect();
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let mut materials: Vec<Material> = Vec::new();
    let mut behind = [0; 2];
    for turn in 0..40_000 {
        if turn % 200 == 0 {
            spare.look();
        }
        let choice = dice.below(4);
        if materials.len() < 600 || (choice == 0 && materials.len() < 900) {
            let mut made = Material::new(&mut dice, &textures, kind);
            let create: extern "system" fn(*mut usize) = unsafe { std::mem::transmute(base + CREATES) };
            create(made.head.as_mut_ptr());
            made.is_read_by_the_card(&mut dice);
            materials.push(made);
        } else if choice == 1 {
            let gone = materials.swap_remove(dice.below(materials.len()));
            gone.blocks().for_each(|block| title.give_back(block));
        } else {
            let k = dice.below(materials.len());
            let material = &mut materials[k];
            material.is_read_by_the_card(&mut dice);
            let head = material.head.as_mut_ptr();
            if choice == 2 && !material.slots.is_empty() {
                let slot = dice.below(material.slots.len());
                material.bound[slot] = Material::texture(&mut dice, &textures);
                if dice.below(2) == 0 {
                    let set: extern "system" fn(*mut usize, usize) = unsafe { std::mem::transmute(base + SETS_A_TEXTURE) };
                    set(head, slot);
                } else {
                    let set: extern "system" fn(*mut usize) = unsafe { std::mem::transmute(base + SETS_THE_TEXTURES) };
                    set(head);
                }
            } else {
                let value = [0xF0 | dice.below(16) as u8; 16];
                let set: extern "system" fn(*mut usize, u32, *const u8, usize) =
                    unsafe { std::mem::transmute(base + SETS_A_PARAMETER) };
                set(head, dice.below(PARAMETERS) as u32 + 1, value.as_ptr(), value.len());
            }
        }
        if turn % 101 == 0 {
            for material in &materials {
                assert!(usize::from(material.parameters[0][4]) < material.sizes.len());
                let of_constants = material.sizes.len();
                for (k, (at, bytes)) in material.blocks().enumerate() {
                    if at >= title.behind() {
                        let table = k == of_constants;
                        let ring = if table { FOR_CONSTANTS..SET_ASIDE } else { 0..FOR_CONSTANTS };
                        let from = at - title.behind();
                        assert!(ring.contains(&from) && from + bytes <= ring.end);
                        behind[usize::from(table)] += 1;
                    }
                }
                assert!(material.table().is_none_or(|table| table.iter().all(|&number| (number as usize) < TEXTURES_HERE)));
            }
        }
    }
    assert!(behind.iter().all(|&count| count > 100), "{behind:?}");
    title.nothing_is_written_outside();
    materials.iter().flat_map(Material::blocks).for_each(|block| title.give_back(block));
    assert!(title.words().iter().all(|&word| word == u32::MAX));
}

#[test]
fn a_ring_gives_each_place_in_turn_and_never_one_that_crosses_its_end() {
    let ring = Ring::of(FOR_CONSTANTS);
    ring.first.store(0x1000, Ordering::Relaxed);
    let whole = 65_535usize.div_ceil(UNIT);
    let places: Vec<usize> = (0..6).map(|_| ring.next(whole)).collect();
    assert_eq!(places, [0, 1, 2, 3, 0, 1].map(|k| 0x1000 + (k << 16)));
    let mut dice = Dice(3);
    let mut end = ring.next(1) + UNIT;
    for _ in 0..20_000 {
        let units = 1 + dice.below(whole);
        let at = ring.next(units);
        assert!(at == end || at == 0x1000);
        assert!(at == end || end + UNIT * units > 0x1000 + FOR_CONSTANTS);
        end = at + UNIT * units;
        assert!(end <= 0x1000 + FOR_CONSTANTS);
    }
    assert!(usize::from(u8::MAX) * 4 <= FOR_TABLES && usize::from(u16::MAX) <= FOR_CONSTANTS);
}

#[test]
fn a_heap_too_small_to_set_a_part_aside_stays_as_the_title_makes_it() {
    let bytes = 2 * SET_ASIDE - UNIT * UNITS_OF_A_WORD;
    let Some(title) = Title::new(bytes, true) else { return };
    assert_eq!(title.units(), bytes / UNIT);
    assert_eq!(read::<[u8; 9]>(title.base + FINDS_NO_ROOM), GIVES_THE_UNIT_BEFORE);
    let (taken, _) = fills(&title, &mut Dice(5));
    assert!(taken.iter().all(|&(at, bytes)| at + bytes <= title.first() + title.bytes));
}

#[test]
fn the_heap_is_asked_for_and_made_where_the_title_does() {
    let calls =
        ASK_FOR_CONSTANTS.iter().chain(&ASK_FOR_A_TABLE).map(|call| (call, TAKE)).chain([(&ASKS_FOR_THE_HEAP, MAKES_THE_HEAP)]);
    for ((rva, bytes), aim) in calls {
        assert_holds(*rva, bytes);
        assert_eq!(aims_at(*rva, bytes, 1, 0), aim);
    }
    assert_holds(FINDS_NO_ROOM, &GIVES_THE_UNIT_BEFORE);
    let within = |(rva, len): (usize, usize), at: usize| (rva..rva + len).contains(&at);
    assert!(within(CODE[0], FINDS_NO_ROOM));
    assert!(ASK_FOR_CONSTANTS.iter().chain(&ASK_FOR_A_TABLE).all(|(at, _)| CODE.into_iter().any(|code| within(code, *at))));
}
