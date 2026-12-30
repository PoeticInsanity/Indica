// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;

use super::super::title_image;
use super::*;

#[test]
fn the_switch_is_on_unless_turned_off() {
    assert!(requested(None) && requested(Some("1")));
    for off in ["0", "off", " OFF ", "false", "no"] {
        assert!(!requested(Some(off)), "{off}");
    }
}

#[test]
fn a_line_is_written_each_time_the_count_takes_a_digit() {
    let told: Vec<u64> = (1..=1_000).filter(|now| takes_a_digit(now - 1, *now)).collect();
    assert_eq!(told, [1, 10, 100, 1_000]);
}

#[test]
fn the_title_holds_the_code_that_was_read() {
    for (rva, bytes) in KNOWN {
        title_image::assert_holds(rva, bytes);
    }
    title_image::assert_aims(&[(ATTACH, 0x196_B95D + 1, 0)]);
    assert_eq!(title_image::BUILD, IMAGE);
}

#[test]
fn no_code_to_find_reads_the_thread_s_block_which_the_loader_rewrites() {
    let reads = |code: &[u8]| code.windows(5).any(|at| matches!(at, [0x65, 0x48 | 0x4C, 0x8B, _, 0x25]));
    assert!(KNOWN.iter().all(|(_, bytes)| !reads(bytes)));
    assert_eq!(ATTACH_FOR_GOOD + ATTACH_FOR_GOOD_BYTES.len() + 9, PAST_THE_THREAD_S_BLOCK);
}

#[test]
fn an_effect_that_was_freed_does_not_come_back() {
    let alive = Effects::new();
    alive.lasts(1);
    assert_eq!(alive.let_go(1, true), LetGo::KeptAlive);
    assert_eq!(alive.let_go(1, false), LetGo::SetAside);
    assert!(alive.is_alive(1, false) && alive.is_alive(1, false));
    assert!(alive.is_alive(2, true));
    assert_eq!(alive.let_go(2, false), LetGo::SetAside);
    assert!(alive.is_alive(2, false) && !alive.is_alive(2, false));
    assert_eq!(alive.let_go(2, true), LetGo::Freed);
    assert!(!alive.is_alive(2, false));
    assert_eq!(alive.let_go(3, false), LetGo::SetAside);
    assert!(alive.is_alive(3, true) && !alive.is_alive(3, false), "a new effect at the address of an old one");
}

const CARRY_OUT: usize = 0x4EE_D290;
const CARRY_OUT_ON_A_BUS: usize = 0x4EE_E490;
const ON_A_BUS: usize = 0x676_7128;
const STARTS_A_THREAD: usize = 0x55D_B994;
const FREES_LATER: usize = 0x1F8_C250;
const STARTED: usize = 0x6E0_8B2C;
const LATER: usize = 0x9E5_0650;
const HELD: [(usize, usize); 6] = [
    (CARRY_OUT, 0x6E),
    (CARRY_OUT_ON_A_BUS, 0x6E0),
    (ON_A_BUS, 0x28),
    (DETACH, 0x8B),
    (ATTACH, 0x82),
    (ATTACH_FOR_GOOD, 0x95),
];
const BUS: usize = 0x820;
const BUS_COUNT: usize = 0x14;
const BUSES: usize = 0x18;
const EVERY_PLACE: u8 = 0xFF;

thread_local! {
    static DONE: RefCell<Vec<(usize, &'static str)>> = const { RefCell::new(Vec::new()) };
}

fn room(bytes: usize) -> usize {
    Box::leak(vec![0u64; bytes.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as usize
}

fn write<T>(at: usize, value: T) {
    unsafe { (at as *mut T).write_volatile(value) };
}

fn done(effect: usize, what: &'static str) {
    DONE.with_borrow_mut(|done| done.push((effect, what)));
}

extern "system" fn frees(effect: usize, _: u32) {
    done(effect, "freed");
}

extern "system" fn begins(effect: usize, _: u32, _: usize) {
    done(effect, "begun");
}

extern "system" fn closes(effect: usize) {
    done(effect, "closed");
}

extern "system" fn sleeps(_: usize) {}

extern "system" fn can_go(_: usize) -> u8 {
    1
}

struct World {
    base: usize,
    mixer: usize,
    bus: usize,
}

fn a_title() -> Option<World> {
    let image = title_image::record(title_image::BUILD)?;
    let page = |rva: usize| rva & !0xFFF..(rva & !0xFFF) + 0x1000;
    let known = KNOWN.map(|(rva, bytes)| (rva, bytes.len()));
    let ends = HELD.into_iter().chain(known).flat_map(|(rva, len)| [page(rva), page(rva + len - 1)]);
    let pages: Vec<_> = ends.chain([STARTS_A_THREAD, FREES_LATER, STARTED, LATER].map(page)).collect();
    let base = title_image::with_pages(0xABC_D000, &pages);
    for (rva, len) in HELD {
        title_image::write(base + rva, image.at(rva, len)?);
    }
    for nothing_to_do in [STARTS_A_THREAD, FREES_LATER] {
        title_image::write(base + nothing_to_do, &[0xC3]);
    }
    let (mixer, bus) = (room(0x1550), room(BUS));
    write(mixer + BUS_COUNT, 1u32);
    write(mixer + BUSES, bus);
    DONE.take();
    Some(World { base, mixer, bus })
}

impl World {
    fn an_effect(&self) -> usize {
        let table = room(0x58);
        for (field, function) in [
            (0x00, frees as *const () as usize),
            (0x08, begins as *const () as usize),
            (0x10, closes as *const () as usize),
            (0x18, sleeps as *const () as usize),
            (0x20, can_go as *const () as usize),
        ] {
            write(table + field, function);
        }
        let effect = room(0x2C0);
        write(effect, table);
        write(effect + 0x1C, 0x0Au32);
        effect
    }

    fn a_lasting_effect(&self) -> usize {
        let lasting = self.an_effect();
        let for_good: extern "system" fn(usize, i32, usize, u32) =
            unsafe { std::mem::transmute(self.base + ATTACH_FOR_GOOD) };
        for_good(self.bus, 0, lasting, 1);
        assert_eq!((DONE.take(), self.held()), (vec![(lasting, "begun")], lasting));
        lasting
    }

    fn held(&self) -> usize {
        unsafe { ((self.bus + EFFECTS) as *const usize).read_volatile() }
    }

    fn carries_out(&self, order: &[u8]) {
        let aligned = room(order.len());
        title_image::write(aligned, order);
        let carry_out: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(self.base + CARRY_OUT) };
        carry_out(self.mixer, aligned);
    }

    fn detaches_all(&self, frees: bool) {
        let mut order = (8u32 << 22 | 2 << 3 | 1).to_le_bytes().to_vec();
        order.extend([EVERY_PLACE, u8::from(frees), 0, 0]);
        self.carries_out(&order);
    }

    fn attaches(&self, effect: usize, begins: bool) {
        let mut order = (0x20u32 << 22 | 1 << 3 | 1).to_le_bytes().to_vec();
        order.extend([0; 4]);
        order.extend(effect.to_le_bytes());
        order.extend([0; 8]);
        order.extend([u8::from(begins), 0, 0, 0, 0, 0, 0, 0]);
        self.carries_out(&order);
    }

    fn begins(&self, own: usize) {
        self.detaches_all(false);
        self.attaches(own, true);
    }

    fn ends(&self, set_aside: usize) {
        self.detaches_all(true);
        if set_aside != 0 {
            self.attaches(set_aside, false);
        }
    }
}

#[test]
fn an_end_carried_out_before_its_beginning_leaves_a_dead_effect_in_the_title_alone() {
    let Some(world) = a_title() else { return };
    let (lasting, own) = (world.a_lasting_effect(), world.an_effect());
    world.ends(lasting);
    assert_eq!((DONE.take(), world.held()), (vec![(lasting, "closed"), (lasting, "freed")], lasting));
    world.begins(own);
    assert_eq!((DONE.take(), world.held()), (vec![(own, "begun")], own));
}

struct Chance(u32);

impl Chance {
    fn one_to(&mut self, most: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 16) % most + 1
    }
}

fn used_once_freed(world: &World, chance: &mut Chance, presets: usize) -> usize {
    world.detaches_all(true);
    DONE.take();
    let lasting = world.a_lasting_effect();
    let (mut late, mut active): (Vec<(u32, usize)>, Option<usize>) = (Vec::new(), None);
    let (mut freed, mut used, mut begun) = (BTreeSet::new(), 0, 0);
    let mut look = |world: &World| {
        for (effect, what) in DONE.take() {
            match what {
                "begun" => _ = freed.remove(&effect),
                "freed" => used += usize::from(!freed.insert(effect)),
                _ => {}
            }
        }
        used += usize::from(freed.contains(&world.held()));
    };
    while begun < presets || !late.is_empty() {
        match active {
            None if begun < presets => {
                active = Some(world.held());
                late.push((chance.one_to(4), world.an_effect()));
                begun += 1;
            }
            Some(set_aside) if chance.one_to(2) == 1 => {
                world.ends(set_aside);
                look(world);
                active = None;
            }
            _ => {}
        }
        late.iter_mut().for_each(|(images, _)| *images = images.saturating_sub(1));
        while late.first().is_some_and(|(images, _)| *images == 0) {
            world.begins(late.remove(0).1);
            look(world);
        }
    }
    used + usize::from(freed.contains(&lasting) && world.held() == lasting)
}

#[test]
fn the_guard_goes_in_the_title_and_no_effect_is_used_once_freed() {
    let Some(alone) = a_title() else { return };
    let mut chance = Chance(7);
    assert!((0..20).map(|_| used_once_freed(&alone, &mut chance, 50)).sum::<usize>() > 20);
    assert_eq!(kept_and_left_out(), [0, 0]);

    let Some(world) = a_title() else { return };
    title_image::write(world.base + ATTACH, &[0x90]);
    assert!(unsafe { place(world.base) }.is_err());
    assert_eq!(unsafe { ((world.base + DETACH) as *const u8).read_volatile() }, DETACH_BYTES[0]);
    title_image::write(world.base + ATTACH, &ATTACH_BYTES[..1]);
    unsafe { place(world.base) }.expect("placed");
    for at in [DETACH, ATTACH, ATTACH_FOR_GOOD] {
        assert_eq!(unsafe { ((world.base + at) as *const u8).read_volatile() }, 0xE9);
    }

    let (lasting, own) = (world.a_lasting_effect(), world.an_effect());
    world.begins(own);
    world.ends(lasting);
    assert_eq!((DONE.take(), world.held()), (vec![(own, "begun"), (own, "closed"), (own, "freed")], lasting));
    assert_eq!(kept_and_left_out(), [0, 0], "in the right order the title does all of it itself");

    let (first, second) = (world.an_effect(), world.an_effect());
    world.ends(lasting);
    world.begins(first);
    assert_eq!((DONE.take(), world.held()), (vec![(first, "begun")], first));
    world.ends(first);
    assert_eq!((DONE.take(), world.held()), (vec![(first, "closed"), (first, "freed")], 0));
    world.begins(second);
    assert_eq!((DONE.take(), world.held()), (vec![(second, "begun")], second));
    assert_eq!(kept_and_left_out(), [1, 1]);

    let used: usize = (0..200).map(|_| used_once_freed(&world, &mut chance, 50)).sum();
    assert_eq!(used, 0);
    assert!(kept_and_left_out().iter().all(|times| *times > 100), "{:?}", kept_and_left_out());
}
