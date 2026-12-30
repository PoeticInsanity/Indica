// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU32};

use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Threading::{CreateSemaphoreW, ReleaseSemaphore, WaitForSingleObject};

use super::super::sound_effects::{ATTACH, DETACH};
use super::super::title_image;
use super::queues::{
    BUS, BUS_COUNT, BUSES, Batch, DATA, IDENTITY, MAIN_THREAD, MIXER, NEXT_NUMBER, PART, PLAYED, RECORDER_S_QUEUE,
    SOUND_THREAD, THREAD_S_QUEUE, THREAD_S_RECORDER, TICK, USED, WRITTEN_PART, may_be_of_the_graph, next_in_order, write,
};
use super::*;

const MAIN: usize = 0;
const SOUND: usize = 1;
const GRAPH: usize = 2;

fn of_the_main_thread(number: u32) -> Batch {
    let sent = 2 * u64::from(number) + 1;
    Batch {
        queue: MAIN,
        part: number as usize % 2,
        number,
        due: true,
        sent,
        began: sent - 2,
        of_the_main_thread: true,
        meets_the_graph: true,
        hurried: false,
    }
}

fn of_the_graph(number: u32, due: bool) -> Batch {
    let sent = 2 * u64::from(number);
    let of_the_main_thread = of_the_main_thread(number);
    Batch {
        queue: GRAPH,
        due,
        sent,
        began: sent - 2,
        of_the_main_thread: false,
        meets_the_graph: false,
        ..of_the_main_thread
    }
}

fn order(waiting: &[Batch]) -> Option<Vec<(usize, u32)>> {
    next_in_order(waiting).map(|run| run.iter().map(|batch| (batch.queue, batch.number)).collect())
}

#[test]
fn what_the_graph_sent_before_the_main_thread_began_to_write_goes_first() {
    let (before, same_image) = (of_the_graph(5, false), of_the_graph(6, false));
    let main = of_the_main_thread(6);
    assert_eq!(order(&[main, before]), Some(vec![(GRAPH, 5), (MAIN, 6)]));
    assert_eq!(order(&[main, before, same_image]), Some(vec![(GRAPH, 5), (MAIN, 6)]));
    assert_eq!(order(&[main, same_image]), None);
    assert_eq!(order(&[main, of_the_graph(6, true)]), None);
    assert_eq!([order(&[main]), order(&[before]), order(&[of_the_graph(5, true)]), order(&[])], [None, None, None, None]);
    assert_eq!(order(&[Batch { due: false, ..main }, before]), None);
}

#[test]
fn two_images_that_wait_together_stay_one_after_the_other() {
    let waiting = [of_the_main_thread(6), of_the_main_thread(7), of_the_graph(5, false), of_the_graph(6, false)];
    assert_eq!(order(&waiting), Some(vec![(GRAPH, 5), (MAIN, 6)]));
    assert_eq!(order(&[waiting[1], waiting[3]]), Some(vec![(GRAPH, 6), (MAIN, 7)]));
    assert_eq!(order(&[waiting[0], waiting[1], waiting[3]]), Some(vec![(MAIN, 6), (GRAPH, 6), (MAIN, 7)]));
}

#[test]
fn the_graph_keeps_its_date_where_the_main_thread_touches_nothing_of_its_own() {
    let main = Batch { meets_the_graph: false, ..of_the_main_thread(6) };
    let graph = of_the_graph(5, false);
    assert_eq!(order(&[main, graph]), None);
    assert_eq!(order(&[Batch { hurried: true, ..main }, graph]), Some(vec![(GRAPH, 5), (MAIN, 6)]));
    let next = of_the_main_thread(7);
    assert_eq!(order(&[main, next, graph]), Some(vec![(MAIN, 6), (GRAPH, 5), (MAIN, 7)]));
}

#[test]
fn in_a_short_image_the_graph_follows_the_main_thread_at_once() {
    let short = Batch { meets_the_graph: false, hurried: true, ..of_the_main_thread(6) };
    let (before, same_image, next) = (of_the_graph(5, false), of_the_graph(6, false), of_the_graph(7, false));
    assert_eq!(order(&[short, before, same_image]), Some(vec![(GRAPH, 5), (MAIN, 6), (GRAPH, 6)]));
    assert_eq!(order(&[short, same_image, next]), Some(vec![(MAIN, 6), (GRAPH, 6)]));
    assert_eq!([order(&[short]), order(&[short, next])], [None, None]);
    let unknown = Batch { sent: 0, began: 0, ..before };
    assert_eq!(order(&[short, unknown, same_image]), None);
    let long = Batch { hurried: false, ..of_the_main_thread(7) };
    assert_eq!(order(&[short, long, same_image, next]), Some(vec![(MAIN, 6), (GRAPH, 6)]));
    assert_eq!(order(&[long, same_image, next]), Some(vec![(GRAPH, 6), (MAIN, 7)]));
}

#[test]
fn two_short_images_fit_between_two_passes_of_the_mixer() {
    let Some(world) = a_title(true) else { return };
    for pass in 0..200 {
        for image in 0..2 {
            assert!(world.is_free(MAIN) && world.is_free(GRAPH), "the game waits for the sound: {pass}, {image}");
            world.image_sent(world.tick());
        }
        (0..2).for_each(|_| drop(world.a_tick()));
    }
}

#[test]
fn the_orders_only_the_main_thread_writes_move_nothing() {
    let order = |kind: u32, operation: u32| may_be_of_the_graph(8 << 22 | operation << 3 | kind);
    assert_eq!([0, 1, 2, 3, 4, 7].map(|kind| order(kind, 0)), [true, true, true, false, false, false]);
    assert_eq!([0, 1, 2, 3].map(|operation| order(3, operation)), [false, false, true, true]);
}

#[test]
fn a_batch_nobody_saw_sent_is_the_title_s_affair() {
    let unknown = Batch { sent: 0, began: 0, ..of_the_graph(4, false) };
    let main = of_the_main_thread(6);
    assert_eq!(order(&[main, unknown]), None);
    assert_eq!(order(&[main, unknown, of_the_graph(5, false)]), None);
    assert_eq!(order(&[Batch { sent: 0, began: 0, ..main }, of_the_graph(5, false)]), None);
}

#[test]
fn each_half_of_a_trial_has_its_own_line() {
    let at = Duration::from_millis;
    let mut told = Told::new();
    assert_eq!(told.a_tick(at(0), true, true), None);
    assert_eq!(told.a_tick(at(9_999), true, true), None);
    let line = told.a_tick(at(10_000), true, true).expect("ten seconds");
    assert!(line.starts_with("sound order: switch=1 seconds=10.0 ticks="), "{line}");
    assert_eq!(told.a_tick(at(12_000), true, true), None);
    let line = told.a_tick(at(13_500), false, true).expect("the switch changed");
    assert!(line.starts_with("sound order: switch=1 seconds=3.5 ticks="), "{line}");
    let line = told.a_tick(at(23_500), false, true).expect("ten seconds");
    assert!(line.starts_with("sound order: switch=0 seconds=10.0 ticks="), "{line}");
    assert_eq!(told.a_tick(at(99_000), true, false), None);
}

#[test]
fn the_title_holds_the_code_that_was_read() {
    for (rva, bytes) in KNOWN {
        title_image::assert_holds(rva, bytes);
    }
    title_image::assert_aims(&[
        (READ, 0x6D_8DEC + 1, 0),
        (NEXT, 0x43A_6C1E + 1, 0),
        (CARRY_OUT, 0x43A_6C39 + 1, 0),
        (EMPTY, 0x43A_6C49 + 1, 0),
        (SIGNAL, 0x43A_6C5D + 1, 0),
        (WAIT, 0x3A_80C3 + 1, 0),
        (WAIT, 0x22_50D2 + 2, 0),
        (SET_ASIDE, 0x83_FBD8 + 1, 0),
    ]);
    assert_eq!(title_image::BUILD, IMAGE);
}

#[test]
fn no_code_to_find_reads_the_thread_s_block_which_the_loader_rewrites() {
    let reads = |code: &[u8]| code.windows(5).any(|at| matches!(at, [0x65, 0x48 | 0x4C, 0x8B, _, 0x25]));
    assert!(KNOWN.iter().all(|(_, bytes)| !reads(bytes)));
}

const READER_STARTS: usize = 0x43A_A610;
const CARRY_OUT_ON_A_BUS: usize = 0x4EE_E490;
const ON_A_BUS: usize = 0x676_7128;
const MARK: usize = 0x7_B980;
const MARKS: usize = 0x676_71D4;
const DETACH_ALL: usize = 0x83_FD00;
const STARTS_A_THREAD: usize = 0x55D_B994;
const FREES_LATER: usize = 0x1F8_C250;
const TAKES_AN_ORDER: usize = 0x4DC_BB90;
const BATCH_OF_THE_THREAD: usize = 0x4DC_BBE0;
const STARTED: usize = 0x6E0_8B2C;
const LATER: usize = 0x9E5_0650;
const HELD: [(usize, usize); 13] = [
    (SEND, 0x6C),
    (READ, 0x20B),
    (READER_STARTS, 0x16),
    (NEXT, 0x48),
    (CARRY_OUT, 0x6E),
    (CARRY_OUT_ON_A_BUS, 0x6E0),
    (EMPTY, 0x18),
    (DETACH, 0x8B),
    (ATTACH, 0x82),
    (SET_ASIDE, 0x11B),
    (MARK, 0xC0),
    (ON_A_BUS, 0x28),
    (MARKS, 0x28),
];

const EVERY_PLACE: u8 = 0xFF;
const IS_ENDING: usize = 0x80D;
const TICK_TIME: Duration = Duration::from_nanos(5_333_333);

thread_local! {
    static DONE: RefCell<Vec<(usize, &'static str)>> = const { RefCell::new(Vec::new()) };
    static ASKED_TO_DETACH: Cell<Option<bool>> = const { Cell::new(None) };
    static SIGNALLED: Cell<u32> = const { Cell::new(0) };
}

fn room(bytes: usize) -> usize {
    Box::leak(vec![0u64; bytes.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as usize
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

extern "system" fn signals(_: usize, _: u32) {
    SIGNALLED.set(SIGNALLED.get() + 1);
}

extern "system" fn takes_an_order(order: usize) -> usize {
    read::<u32>(order) as usize
}

extern "system" fn has_no_batch() -> usize {
    SIGNALLED.set(SIGNALLED.get() + 1);
    0
}

extern "system" fn asks_to_detach(_: u32, frees: u8) {
    ASKED_TO_DETACH.set(Some(frees != 0));
}

fn jump(at: usize, to: usize) {
    let mut code = [0x48, 0xB8, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xE0];
    code[2..10].copy_from_slice(&to.to_le_bytes());
    title_image::write(at, &code);
}

struct World {
    base: usize,
    mixer: usize,
    bus: usize,
    title: Title,
    sends: Sends,
    places: Places,
    in_order: bool,
}

struct Preset {
    at: usize,
    own: usize,
}

fn a_title(in_order: bool) -> Option<World> {
    let image = title_image::record(title_image::BUILD)?;
    let page = |rva: usize| rva & !0xFFF..(rva & !0xFFF) + 0x1000;
    let known = KNOWN.map(|(rva, bytes)| (rva, bytes.len()));
    let pages: Vec<_> = HELD
        .into_iter()
        .chain(known)
        .flat_map(|(rva, len)| [page(rva), page(rva + len - 1)])
        .chain([SIGNAL, DETACH_ALL, STARTS_A_THREAD, FREES_LATER, 0x9AE_9950, MIXER, STARTED, LATER, TAKES_AN_ORDER].map(page))
        .collect();
    let base = title_image::with_pages(0xABC_D000, &pages);
    for (rva, len) in HELD {
        title_image::write(base + rva, image.at(rva, len)?);
    }
    jump(base + SIGNAL, signals as *const () as usize);
    jump(base + DETACH_ALL, asks_to_detach as *const () as usize);
    for nothing_to_do in [STARTS_A_THREAD, FREES_LATER] {
        title_image::write(base + nothing_to_do, &[0xC3]);
    }
    let identities = [MAIN_THREAD, SOUND_THREAD, 0x5EED_0001];
    let queues = room(8 * identities.len());
    for (index, identity) in identities.into_iter().enumerate() {
        let queue = room(0xD8);
        for part in 0..2 {
            write(queue + PART * part, room(0x50));
            write(queue + PART * part + DATA, room(0x400));
            write(queue + PART * part + 0x10, 0x400u32);
        }
        write(queue + IDENTITY, identity);
        write(queue + WRITTEN_PART, 1u32);
        write(queues + 8 * index, queue);
    }
    write(base + 0x9AE_9950, queues);
    write(base + 0x9AE_9958, identities.len() as u16);
    let (mixer, bus) = (room(0x1550), room(BUS));
    write(mixer + BUS_COUNT, 1u32);
    write(mixer + BUSES, bus);
    write(mixer + TICK, 100u32);
    write(base + MIXER, mixer);
    DONE.take();
    SIGNALLED.set(0);
    Some(World { base, mixer, bus, title: Title::at(base), sends: Sends::new(), places: Places::new(), in_order })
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
        write(self.bus + EFFECTS, lasting);
        lasting
    }

    fn a_preset(&self) -> Preset {
        let at = room(0x100);
        write(at, PLACES as u32);
        write(at + 0x08, room(0x10 * PLACES));
        Preset { at, own: self.an_effect() }
    }

    fn write_order(&self, queue: usize, order: &[u8]) {
        let aligned = room(order.len());
        title_image::write(aligned, order);
        if places::changes_the_places(aligned) {
            self.places.order_written(&self.title, queue, 0, aligned);
        }
        let queue = self.title.queue(queue).expect("three queues");
        let part = queue + PART * read::<u32>(queue + WRITTEN_PART) as usize;
        let used = read::<u32>(part + USED);
        title_image::write(read::<usize>(part + DATA) + used as usize, order);
        write(part + USED, used + order.len() as u32);
    }

    fn detaches(&self, queue: usize, frees: bool) {
        let mut order = (8u32 << 22 | 2 << 3 | 1).to_le_bytes().to_vec();
        order.extend([EVERY_PLACE, u8::from(frees), 0, 0]);
        self.write_order(queue, &order);
    }

    fn attaches(&self, queue: usize, effect: usize, place: u8, begins: bool) {
        let mut order = (0x20u32 << 22 | 1 << 3 | 1).to_le_bytes().to_vec();
        order.extend([0; 4]);
        order.extend(effect.to_le_bytes());
        order.extend([0; 8]);
        order.extend([u8::from(begins), place, 0, 0, 0, 0, 0, 0]);
        self.write_order(queue, &order);
    }

    fn does_nothing(&self, queue: usize) {
        self.write_order(queue, &(4u32 << 22 | 7).to_le_bytes());
    }

    fn begins(&self, preset: &Preset) {
        let set_aside: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(self.base + SET_ASIDE) };
        match self.places.once_all_is_played(&self.title, 0).filter(|_| self.in_order) {
            Some(effects) => set_aside(preset.at, bus_that_holds(&effects, 0).as_ptr() as usize),
            None => set_aside(preset.at, self.bus),
        }
        if let Some(frees) = ASKED_TO_DETACH.take() {
            self.detaches(GRAPH, frees);
        }
        self.attaches(GRAPH, preset.own, 0, true);
    }

    fn set_aside_by(&self, preset: &Preset) -> Vec<(usize, u8)> {
        let list = read::<usize>(preset.at + 0x08);
        (0..read::<u32>(preset.at + 0x04) as usize).map(|n| (read(list + 0x10 * n), read(list + 0x10 * n + 8))).collect()
    }

    fn ends(&self, preset: &Preset) {
        self.detaches(MAIN, true);
        write(self.bus + IS_ENDING, 1u8);
        let mut has_ended = (0x0Cu32 << 22 | 7 << 3 | 1).to_le_bytes().to_vec();
        has_ended.extend([9, 0, 0, 0, 0, 0, 0, 0]);
        self.write_order(MAIN, &has_ended);
        for (effect, place) in self.set_aside_by(preset) {
            self.attaches(MAIN, effect, place, false);
        }
    }

    fn sends(&self, queue: usize, date: u32) {
        self.sends.note(&self.title, queue, TICK_TIME * self.tick());
        let send: extern "system" fn(u32, u32) = unsafe { std::mem::transmute(self.base + SEND) };
        send(queue as u32, date);
    }

    fn image_sent(&self, date: u32) {
        self.sends(GRAPH, date);
        self.sends(MAIN, 0);
    }

    fn a_tick(&self) -> (u64, Vec<Crossing>, usize) {
        write(self.mixer + TICK, self.tick() + 1);
        let crossings = Crossing::all(&self.title, &self.sends, self.mixer);
        let early = if self.in_order { self.sends.put_in_order(&self.title, self.mixer) } else { 0 };
        let left = Crossing::all(&self.title, &self.sends, self.mixer);
        let read: extern "system" fn(usize) = unsafe { std::mem::transmute(self.base + READ) };
        read(self.mixer);
        (early, crossings, left.iter().filter(|crossing| crossing.batch.meets_the_graph).count())
    }

    fn tick(&self) -> u32 {
        read(self.mixer + TICK)
    }

    fn slot(&self) -> usize {
        read(self.bus + EFFECTS)
    }

    fn waiting(&self) -> usize {
        self.title.waiting(&self.sends, self.tick()).len()
    }

    fn is_free(&self, queue: usize) -> bool {
        self.title.batch_waited_for(queue).is_some_and(|(header, _)| read::<u8>(header + 0x28) == 0)
    }
}

fn an_effect_begins_then_ends_in_the_next_image(world: &World) -> (usize, Preset) {
    let (lasting, preset) = (world.a_lasting_effect(), world.a_preset());
    world.image_sent(world.tick());
    (0..3).for_each(|_| drop(world.a_tick()));
    world.begins(&preset);
    world.image_sent(world.tick());
    world.a_tick();
    world.ends(&preset);
    world.image_sent(world.tick());
    (lasting, preset)
}

#[test]
fn the_title_alone_frees_the_effect_it_then_puts_back() {
    let Some(world) = a_title(false) else { return };
    let (lasting, _) = an_effect_begins_then_ends_in_the_next_image(&world);
    let (early, crossings, wrong) = world.a_tick();
    assert_eq!((early, crossings.len(), crossings[0].bus, wrong), (0, 1, Some(0), 1));
    assert_eq!(DONE.take(), [(lasting, "closed"), (lasting, "freed")]);
    assert_eq!(world.slot(), lasting);
}

#[test]
fn in_order_the_effect_begins_then_ends_and_the_lasting_one_comes_back_alive() {
    let Some(world) = a_title(true) else { return };
    let (lasting, preset) = an_effect_begins_then_ends_in_the_next_image(&world);
    let (early, crossings, wrong) = world.a_tick();
    assert_eq!((early, crossings.len(), crossings[0].bus, wrong), (2, 1, Some(0), 0));
    assert_eq!(DONE.take(), [(preset.own, "begun"), (preset.own, "closed"), (preset.own, "freed")]);
    assert_eq!(world.slot(), lasting);
}

#[test]
fn an_effect_that_begins_before_the_end_of_another_is_carried_out_sets_the_lasting_one_aside() {
    for in_order in [false, true] {
        let Some(world) = a_title(in_order) else { return };
        let (lasting, first, second) = (world.a_lasting_effect(), world.a_preset(), world.a_preset());
        world.begins(&first);
        world.image_sent(world.tick());
        (0..4).for_each(|_| drop(world.a_tick()));
        world.ends(&first);
        world.begins(&second);
        assert_eq!(world.set_aside_by(&second), if in_order { vec![(lasting, 0)] } else { Vec::new() });
        world.image_sent(world.tick());
        (0..4).for_each(|_| drop(world.a_tick()));
        world.ends(&second);
        world.image_sent(world.tick());
        (0..4).for_each(|_| drop(world.a_tick()));
        assert_eq!((world.slot(), world.waiting()), (if in_order { lasting } else { 0 }, 0));
        assert_eq!(read::<u8>(world.bus + IS_ENDING), 0);
        let freed: Vec<usize> = DONE.take().iter().filter(|done| done.1 == "freed").map(|done| done.0).collect();
        assert_eq!(freed, [first.own, second.own]);
    }
}

#[test]
fn a_task_of_the_graph_writes_for_the_queue_of_its_recorder() {
    let (thread, recorder) = (room(0x1100), room(0x30));
    write(thread + THREAD_S_QUEUE, MAIN as u32);
    assert_eq!(Title::queue_of(thread), MAIN);
    write(thread + THREAD_S_QUEUE, NO_QUEUE);
    write(thread + THREAD_S_RECORDER, recorder);
    write(recorder + RECORDER_S_QUEUE, GRAPH as u32);
    assert_eq!(Title::queue_of(thread), GRAPH);
}

#[test]
fn a_batch_waits_from_its_first_order_until_it_is_carried_out() {
    let Some(world) = a_title(true) else { return };
    let queue = world.title.queue(GRAPH).expect("three queues");
    world.image_sent(world.tick());
    assert!(world.title.still_waits(GRAPH, 0), "sent");
    (0..4).for_each(|_| drop(world.a_tick()));
    assert!(!world.title.still_waits(GRAPH, 0) && world.title.still_waits(GRAPH, 1), "written");
    write(queue + NEXT_NUMBER, 2u32);
    assert!(world.title.still_waits(GRAPH, 1), "being sent");
    write(queue + PLAYED, 1u32);
    assert!(!world.title.still_waits(GRAPH, 1) && !world.title.still_waits(3, 1));
    assert!(!world.title.still_waits(GRAPH, 5_000), "the queue was made again");
}

#[test]
fn what_was_written_over_a_batch_still_to_be_carried_out_waits_with_it() {
    let Some(world) = a_title(true) else { return };
    let waiting = || (0..6).filter(|number| world.title.still_waits(GRAPH, *number)).collect::<Vec<_>>();
    world.image_sent(world.tick());
    (0..4).for_each(|_| drop(world.a_tick()));
    (1..=4).for_each(|_| world.image_sent(world.tick()));
    assert_eq!(waiting(), [1, 2, 3, 4, 5]);
    (0..4).for_each(|_| drop(world.a_tick()));
    assert_eq!(waiting(), [5]);
}

#[test]
fn the_places_are_read_again_on_the_bus_once_its_orders_are_carried_out() {
    let Some(world) = a_title(true) else { return };
    let (lasting, preset) = (world.a_lasting_effect(), world.a_preset());
    assert_eq!(world.places.once_all_is_played(&world.title, 0), None);
    world.begins(&preset);
    let places = world.places.once_all_is_played(&world.title, 0).expect("written, not sent");
    assert_eq!((places[0], places[1..].iter().sum::<usize>()), (preset.own, 0));
    world.image_sent(world.tick());
    assert!(world.places.once_all_is_played(&world.title, 0).is_some(), "sent, not carried out");
    (0..4).for_each(|_| drop(world.a_tick()));
    assert_eq!(world.places.once_all_is_played(&world.title, 0), None);
    write(world.bus + EFFECTS, lasting);
    world.attaches(GRAPH, preset.own, 7, true);
    let places = world.places.once_all_is_played(&world.title, 0).expect("written, not sent");
    assert_eq!((places[0], places[7]), (lasting, preset.own));
    world.attaches(GRAPH, 0, 0, true);
    world.attaches(GRAPH, preset.own, 200, true);
    assert_eq!(world.places.once_all_is_played(&world.title, 0), Some(places));
}

#[test]
fn a_batch_carried_out_early_leaves_its_queue_as_the_title_leaves_it() {
    for in_order in [false, true] {
        let Some(world) = a_title(in_order) else { return };
        let preset = world.a_preset();
        world.image_sent(world.tick());
        world.attaches(GRAPH, preset.own, 0, true);
        world.image_sent(world.tick());
        let early = (0..4).map(|_| world.a_tick().0).sum::<u64>();
        world.detaches(MAIN, false);
        world.image_sent(world.tick());
        let early = early + (0..4).map(|_| world.a_tick().0).sum::<u64>();
        assert_eq!((early, SIGNALLED.take(), world.waiting()), (2 * u64::from(in_order), 6, 0));
        for queue in [MAIN, GRAPH].map(|queue| world.title.queue(queue).expect("three queues")) {
            assert_eq!((read::<u32>(queue + PLAYED), read::<u32>(queue + NEXT_NUMBER)), (2, 3));
            assert_eq!([0, 1].map(|part| read::<u32>(queue + PART * part + USED)), [0, 0]);
        }
    }
}

#[test]
fn at_the_pace_of_the_console_nothing_is_carried_out_early() {
    let Some(world) = a_title(true) else { return };
    let mut early = 0;
    for ticks in [3, 6] {
        for _ in 0..50 {
            world.detaches(MAIN, false);
            world.image_sent(world.tick());
            early += (0..ticks).map(|_| world.a_tick().0).sum::<u64>();
        }
    }
    assert_eq!((early, world.waiting()), (0, 0));
}

#[test]
fn the_sound_thread_keeps_its_own_dates_and_its_own_wait() {
    let Some(world) = a_title(true) else { return };
    world.sends(SOUND, world.tick());
    world.sends(SOUND, world.tick());
    world.image_sent(world.tick());
    world.detaches(MAIN, false);
    world.image_sent(world.tick());
    assert_eq!(world.title.batch_waited_for(SOUND), None);
    let of_the_main_thread = |queue: usize| world.title.batch_waited_for(queue).map(|(_, main)| main);
    assert_eq!([MAIN, GRAPH].map(of_the_main_thread), [Some(true), Some(false)]);
    assert_eq!((world.a_tick().0, SIGNALLED.get()), (2, 4));
    let sound = world.title.queue(SOUND).expect("three queues");
    assert_eq!([0, 1].map(|part| read::<u8>(read::<usize>(sound + PART * part) + 0x28)), [1, 1]);
}

struct Chance(u32);

impl Chance {
    fn one_to(&mut self, most: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 16) % most + 1
    }
}

fn plays(world: &World, pace: &[u32], images: usize) -> (usize, Vec<usize>, usize) {
    let (lasting, mut chance) = (world.a_lasting_effect(), Chance(7));
    let (mut active, mut left, mut owned, mut wrong): (Option<Preset>, u32, Vec<usize>, usize) = (None, 1, Vec::new(), 0);
    let until_free = |queue: usize, wrong: &mut usize| {
        while world.title.batch_waited_for(queue).is_some_and(|(header, _)| read::<u8>(header + 0x28) != 0) {
            *wrong += world.a_tick().2;
        }
    };
    for ticks in pace.iter().copied().cycle().take(images) {
        until_free(MAIN, &mut wrong);
        world.does_nothing(MAIN);
        left -= 1;
        if left == 0 && active.is_some() {
            world.ends(&active.take().expect("active"));
            left = chance.one_to(3);
        }
        wrong += (0..ticks).map(|_| world.a_tick().2).sum::<usize>();
        until_free(GRAPH, &mut wrong);
        let date = world.tick();
        if left == 0 {
            let preset = world.a_preset();
            world.begins(&preset);
            owned.push(preset.own);
            active = Some(preset);
            left = chance.one_to(3);
        }
        world.image_sent(date);
    }
    (0..5).for_each(|_| wrong += world.a_tick().2);
    if let Some(preset) = active {
        world.ends(&preset);
        world.image_sent(world.tick());
        (0..5).for_each(|_| wrong += world.a_tick().2);
    }
    (lasting, owned, wrong)
}

#[test]
fn at_every_pace_each_effect_begins_and_ends_once_and_the_lasting_one_stays() {
    let paces: [&[u32]; 13] =
        [&[7, 6], &[6], &[4, 3], &[3], &[3, 2], &[2], &[2, 2, 1], &[2, 1], &[1], &[2, 0], &[2, 2, 0], &[4, 0, 2], &[1, 0]];
    for pace in paces {
        let Some(world) = a_title(true) else { return };
        let (lasting, owned, wrong) = plays(&world, pace, 600);
        let done = DONE.take();
        assert_eq!((world.slot(), world.waiting(), wrong), (lasting, 0, 0), "{pace:?}");
        assert!(done.iter().all(|(effect, _)| *effect != lasting), "{pace:?}");
        assert!(owned.len() > 100, "{pace:?}: {}", owned.len());
        for own in owned {
            let of_it: Vec<&str> = done.iter().filter(|(effect, _)| *effect == own).map(|(_, what)| *what).collect();
            assert_eq!(of_it, ["begun", "closed", "freed"], "{pace:?}");
        }
    }
}

#[test]
fn the_title_alone_loses_its_lasting_effect_at_seventy_five_images_a_second() {
    let Some(world) = a_title(false) else { return };
    let (lasting, _, wrong) = plays(&world, &[3, 2], 600);
    assert!(DONE.take().contains(&(lasting, "freed")) && wrong != 0);
}

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(20);

fn a_batch(count: i32) -> usize {
    let header = room(0x50);
    write(header, unsafe { CreateSemaphoreW(std::ptr::null(), count, 0x7FFF, std::ptr::null()) } as usize);
    write(header + 0x28, 1u8);
    header
}

fn is_played(header: usize) {
    write(header + 0x28, 0u8);
    unsafe { ReleaseSemaphore(read::<usize>(header) as _, 1, std::ptr::null_mut()) };
}

fn takes_a_count(header: usize) -> bool {
    unsafe { WaitForSingleObject(read::<usize>(header) as _, 0) == WAIT_OBJECT_0 }
}

#[test]
fn a_thread_waits_until_its_batch_is_played() {
    let (header, waits) = (a_batch(40), Waits::new());
    let waited = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(SHORT);
            is_played(header);
            waits.the_mixer_passed();
        });
        waits.until_played(header, Some(LONG)).expect("it was not played yet")
    });
    assert!(waited.played, "{waited:?}");
    assert_eq!(waits.until_played(header, Some(LONG)), None);
}

#[test]
fn a_wait_takes_one_count_and_leaves_those_of_a_loading() {
    for of_a_loading in [0, 1, 3] {
        let (header, waits) = (a_batch(of_a_loading), Waits::new());
        for _ in 0..40 {
            write(header + 0x28, 1u8);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    std::thread::sleep(Duration::from_millis(1));
                    is_played(header);
                    waits.the_mixer_passed();
                });
                waits.until_played(header, Some(LONG));
            });
            assert_eq!(read::<u8>(header + 0x28), 0);
        }
        let left = (0..100).take_while(|_| takes_a_count(header)).count() as i32;
        let expected = if of_a_loading == 0 { 0..=1 } else { of_a_loading..=of_a_loading };
        assert!(expected.contains(&left), "a sound of the pause menu waits for one of them: {of_a_loading}, {left}");
    }
}

#[test]
fn a_mixer_that_stops_for_sixty_images_never_makes_the_graph_write_over_a_batch() {
    const STOPPED: Duration = Duration::from_millis(150);
    const CAPACITY: u32 = 0x1_0000;
    const AN_IMAGE: u32 = 9_936;
    let (parts, waits) = ([a_batch(0), a_batch(0)], Waits::new());
    let (sizes, ended) = ([AtomicU32::new(AN_IMAGE), AtomicU32::new(AN_IMAGE)], AtomicBool::new(false));
    let is_waiting = |part: usize| read::<u8>(parts[part] + 0x28) != 0;
    let (began, mut most, mut written_over) = (Instant::now(), 0, 0);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(STOPPED);
            let mut part = 0;
            while !ended.load(Ordering::Acquire) {
                if is_waiting(part) {
                    sizes[part].store(0, Ordering::Relaxed);
                    is_played(parts[part]);
                    waits.the_mixer_passed();
                    part = 1 - part;
                }
                std::thread::yield_now();
            }
        });
        for part in (0..60).map(|image| image % 2) {
            waits.until_played(parts[part], None);
            written_over += u32::from(is_waiting(part));
            most = most.max(sizes[part].fetch_add(AN_IMAGE, Ordering::Relaxed) + AN_IMAGE);
            write(parts[part] + 0x28, 1u8);
        }
        ended.store(true, Ordering::Release);
    });
    assert_eq!((written_over, most), (0, AN_IMAGE), "a batch holds {CAPACITY} bytes, and the title stops past them");
    assert!(began.elapsed() >= STOPPED);
}

#[test]
fn a_mixer_that_stops_holds_a_thread_once() {
    let (header, waits) = (a_batch(3), Waits::new());
    let waited = waits.until_played(header, Some(SHORT)).expect("it is not played");
    assert!(!waited.played && waited.took >= SHORT, "{waited:?}");
    let again = waits.until_played(header, Some(SHORT)).expect("it is not played");
    assert_eq!((again.played, again.took), (false, Duration::ZERO));
    waits.the_mixer_passed();
    assert!(waits.until_played(header, Some(SHORT)).expect("it is not played").took >= SHORT);
    is_played(header);
    assert_eq!(waits.until_played(header, Some(SHORT)), None);
    assert!(!takes_a_count(header), "one count for each wait");
}

#[test]
fn the_hooks_go_in_the_title_and_keep_its_sound_whole() {
    let Some(world) = a_title(true) else { return };
    for (rva, bytes) in KNOWN {
        title_image::write(world.base + rva, bytes);
    }
    title_image::write(world.base + NEXT, &[0x90]);
    assert!(unsafe { place(world.base) }.is_err());
    assert_eq!(read::<u8>(world.base + SEND), SEND_BYTES[0]);
    title_image::write(world.base + NEXT, &NEXT_BYTES);
    unsafe { place(world.base) }.expect("placed");
    for (rva, _, _, _, body) in hooks() {
        assert_eq!(read::<u8>(world.base + rva), 0xE9);
        assert_ne!(body.load(Ordering::Relaxed), 0);
    }
    assert!(unsafe { place(world.base) }.is_err());
    jump(world.base + SIGNAL, signals as *const () as usize);
    let title_sends: extern "system" fn(u32, u32) = unsafe { std::mem::transmute(world.base + SEND) };
    let title_reads: extern "system" fn(usize) = unsafe { std::mem::transmute(world.base + READ) };
    let image_sent = || {
        title_sends(GRAPH as u32, world.tick());
        title_sends(MAIN as u32, 0);
    };
    let counted = |what: Count| COUNTED[what as usize].load(Ordering::Relaxed);
    let (lasting, preset) = (world.a_lasting_effect(), world.a_preset());
    title_sends(NO_QUEUE, 0);
    image_sent();
    world.begins(&preset);
    image_sent();
    title_reads(world.mixer);
    world.ends(&preset);
    image_sent();
    title_reads(world.mixer);
    assert_eq!(DONE.take(), [(preset.own, "begun"), (preset.own, "closed"), (preset.own, "freed")]);
    assert_eq!((world.slot(), counted(Count::Wrong)), (lasting, 0));
    assert_eq!([Count::Begun, Count::Passed, Count::Meeting, Count::SameBus].map(counted), [1, 1, 0, 0]);
    for pass in 0..20 {
        for image in 0..2 {
            assert!(world.is_free(MAIN) && world.is_free(GRAPH), "the game waits for the sound: {pass}, {image}");
            image_sent();
        }
        title_reads(world.mixer);
    }

    jump(world.base + TAKES_AN_ORDER, takes_an_order as *const () as usize);
    jump(world.base + BATCH_OF_THE_THREAD, has_no_batch as *const () as usize);
    let title_writes: extern "system" fn(u32, usize) -> usize =
        unsafe { std::mem::transmute(WRITE_BODY.load(Ordering::Relaxed)) };
    let title_waits: extern "system" fn() = unsafe { std::mem::transmute(WAIT_BODY.load(Ordering::Relaxed)) };
    let order = room(8);
    write(order, 0x0200_0010u32);
    assert_eq!(title_writes(23, order), 0x0200_0010 | 23 << 11 | 1);
    SIGNALLED.set(0);
    title_waits();
    assert_eq!(SIGNALLED.get(), 1);
}
