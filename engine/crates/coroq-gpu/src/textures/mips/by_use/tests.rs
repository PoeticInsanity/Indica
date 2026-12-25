// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::to_card::tests::{shown, texture_of};
use super::super::{handle_of, with_mips};
use super::*;
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};
use crate::textures::events::Maker;

const MB: u64 = 1 << 20;
const PICTURES_A_SECOND: u32 = 7;

static LENT: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());

fn lend<T>(memory: &[T]) -> usize {
    let at = memory.as_ptr() as u64;
    LENT.lock().unwrap().push((at, at + size_of_val(memory) as u64));
    at as usize
}

pub(super) fn lent(at: u64) -> bool {
    LENT.lock().unwrap().iter().any(|&(from, to)| (from..to).contains(&at))
}

fn at(slot: usize, texture: usize, mb: u64, in_pc: bool) -> Standing {
    Standing { slot, generation: 1, texture, bytes: mb * MB, in_pc }
}

struct Played {
    count: Count,
    times: Vec<u32>,
    pictures: u32,
    by_rays: Vec<usize>,
    unknown: Vec<usize>,
}

impl Played {
    fn new(slots: usize) -> Self {
        Played { count: Count::new(), times: vec![0; slots], pictures: 0, by_rays: Vec::new(), unknown: Vec::new() }
    }

    fn second(&mut self, standing: &[Standing], named: &[usize]) -> Vec<Texture> {
        self.pictures += PICTURES_A_SECOND;
        named.iter().for_each(|&slot| self.times[slot] += PICTURES_A_SECOND);
        self.look(standing).expect("pictures were counted")
    }

    fn look(&mut self, standing: &[Standing]) -> Option<Vec<Texture>> {
        let known = |slot: usize, _| Known { any: !self.unknown.contains(&slot), by_rays: self.by_rays.contains(&slot) };
        self.count.second(standing.to_vec(), self.pictures, |slot| self.times[slot], known)
    }

    fn seconds(&mut self, seconds: u32, standing: &[Standing], named: &[usize]) -> Vec<Texture> {
        (0..seconds).map(|_| self.second(standing, named)).last().expect("a second at least")
    }
}

fn in_pc_on_paper(textures: &[Texture]) -> Vec<usize> {
    textures.iter().filter(|t| t.past.in_pc).map(|t| t.slot).collect()
}

#[test]
fn what_the_draws_name_is_told_by_place_and_each_texture_counts_once() {
    let mut played = Played::new(4);
    let standing = [at(0, 10, 4, false), at(1, 20, 2, true), at(2, 20, 2, true), at(3, 30, 8, true)];
    let textures = played.second(&standing, &[0, 1, 2]);
    assert_eq!(textures.iter().map(|t| (t.slot, t.named)).collect::<Vec<_>>(), [(0, 7), (1, 7), (3, 0)]);
    let sums = played.count.sums;
    assert_eq!((sums.pictures, sums.named), (7, [7 * 4 * MB, 7 * 2 * MB]), "two handles show one texture");
    played.times[0] += 3;
    played.pictures += PICTURES_A_SECOND;
    assert_eq!(played.look(&standing).unwrap()[0].named, 3, "three pictures in seven");
    assert!(played.look(&standing).is_none(), "no picture was counted");
}

#[test]
fn what_is_still_named_later_is_told_after_one_five_fifteen_and_sixty_seconds() {
    let mut played = Played::new(3);
    let standing = [at(0, 1, 6, false), at(1, 2, 2, false), at(2, 3, 2, false)];
    played.second(&standing, &[0, 1]);
    played.count.sums = Sums::default();
    played.second(&standing, &[0, 2]);
    assert_eq!(played.count.sums.still[0], [8 * MB, 6 * MB]);
    assert_eq!(played.count.sums.new_most, 2 * MB);
    played.seconds(3, &standing, &[0]);
    played.count.sums = Sums::default();
    played.second(&standing, &[0]);
    assert_eq!(played.count.sums.still[1], [8 * MB, 6 * MB], "named five seconds ago");
    played.seconds(9, &standing, &[0]);
    played.count.sums = Sums::default();
    played.second(&standing, &[1]);
    assert_eq!(played.count.sums.still[2], [8 * MB, 2 * MB]);
    assert_eq!(played.count.sums.still[0], [6 * MB, 0]);
    played.seconds(44, &standing, &[0]);
    played.count.sums = Sums::default();
    let textures = played.second(&standing, &[0]);
    assert_eq!(played.count.sums.still[3], [8 * MB, 6 * MB]);
    assert_eq!(textures.iter().map(|t| t.past.quiet()).collect::<Vec<_>>(), [0, 45, 59]);
}

#[test]
fn a_texture_leaves_on_paper_only_once_it_has_rested_and_its_list_is_known() {
    let mut played = Played::new(6);
    played.unknown = vec![3];
    let standing: Vec<_> = (0..6).map(|n| at(n, n + 1, 4, n >= 4)).collect();
    let textures = played.seconds(IDLE - 1, &standing, &[0, 1, 4, 5]);
    assert_eq!(in_pc_on_paper(&textures), [4, 5], "nothing has rested long enough");
    assert_eq!((played.count.sums.waited, played.count.sums.left), (8 * MB, 0));
    let textures = played.second(&standing, &[0, 1, 4, 5]);
    assert_eq!(in_pc_on_paper(&textures), [2, 5], "one gave way, and nothing is known of the other one");
    assert_eq!((played.count.sums.came, played.count.sums.left), (4 * MB, 4 * MB));
    assert_eq!(textures.iter().map(Texture::used).collect::<Vec<_>>()[2..4], [Used::Idle, Used::Unknown]);

    played.count.sums = Sums::default();
    let textures = played.seconds(2, &standing, &[0, 1, 2, 4, 5]);
    assert_eq!(played.count.sums.back, 4 * MB, "named again just after it left");
    assert_eq!(in_pc_on_paper(&textures), [2, 5]);
    assert_eq!(played.count.sums.sorted_named, 2 * 7 * 8 * MB);
    assert_eq!(played.count.sums.named[1], 2 * 7 * 8 * MB);
    played.count.sums = Sums::default();
    played.seconds(SOON + 3, &standing, &[0, 1, 4]);
    played.second(&standing, &[0, 1, 2, 4]);
    assert_eq!(played.count.sums.back, 0, "it left long ago");
}

#[test]
fn what_rays_may_hit_comes_back_after_what_is_drawn_and_never_leaves_for_it() {
    let mut played = Played::new(5);
    played.by_rays = vec![0, 3];
    let standing: Vec<_> = (0..5).map(|n| at(n, n + 1, 4, n >= 3)).collect();
    let textures = played.seconds(IDLE, &standing, &[4]);
    assert_eq!(textures.iter().map(Texture::used).collect::<Vec<_>>(), [Used::ByRays, Used::Idle, Used::Idle, Used::ByRays, Used::Drawn]);
    assert_eq!(in_pc_on_paper(&textures), [1, 2]);
    let more: Vec<_> = standing.iter().copied().chain([at(5, 6, 4, true)]).collect();
    played.times.push(0);
    let textures = played.seconds(IDLE + 5, &more, &[4, 5]);
    assert_eq!(in_pc_on_paper(&textures), [1, 2, 5], "it waits rather than make one the rays may hit leave");
    let less: Vec<_> = more.iter().map(|s| Standing { in_pc: s.slot >= 2, ..*s }).collect();
    assert_eq!(in_pc_on_paper(&played.second(&less, &[4, 5])).len(), 4, "the card has less room");
    assert!(!in_pc_on_paper(&played.second(&less, &[4, 5])).contains(&4), "what is drawn leaves last");
}

#[test]
fn a_texture_takes_on_paper_only_the_place_of_one_of_its_size() {
    let mut played = Played::new(5);
    let sizes = [4, 4, 4, 8, 8];
    let standing: Vec<_> = (0..5).map(|n| at(n, n + 1, sizes[n], n >= 3)).collect();
    let textures = played.seconds(IDLE + 1, &standing, &[3, 4]);
    assert_eq!(in_pc_on_paper(&textures), [3, 4], "the smaller ones stand in other heaps");
    let more: Vec<_> = standing.iter().copied().chain([at(5, 6, 6, false)]).collect();
    played.times.push(0);
    let textures = played.seconds(IDLE + 1, &more, &[3, 4]);
    assert_eq!(in_pc_on_paper(&textures), [3, 4], "it leaves less room than it takes");
    let more: Vec<_> = more.iter().map(|s| Standing { bytes: if s.slot == 5 { 9 * MB } else { s.bytes }, ..*s }).collect();
    assert_eq!(in_pc_on_paper(&played.second(&more, &[3, 4])), [4, 5]);
}

#[test]
fn a_texture_two_handles_show_stays_on_paper_where_it_is() {
    let mut played = Played::new(6);
    let standing = [at(0, 1, 4, false), at(1, 1, 4, false), at(2, 2, 4, false), at(3, 3, 4, true), at(4, 3, 4, true), at(5, 4, 4, true)];
    let textures = played.seconds(IDLE + 1, &standing, &[3, 4]);
    assert_eq!(textures.iter().map(|t| (t.slot, t.shared, t.past.in_pc)).collect::<Vec<_>>(), [(0, true, false), (2, false, false), (3, true, true), (5, false, true)]);
    let textures = played.seconds(2, &standing, &[3, 5]);
    assert_eq!(in_pc_on_paper(&textures), [2, 3], "only what one handle shows changes places");
}

#[test]
fn a_second_moves_little_on_paper_and_a_texture_just_shown_is_not_idle() {
    let mut played = Played::new(41);
    let old: Vec<_> = (0..40).map(|n| at(n, n + 1, 8, n >= 20)).collect();
    let (first, last): (Vec<usize>, Vec<usize>) = (0..40).partition(|n| *n < 20);
    played.seconds(IDLE + 2, &old, &first);
    let mut left = vec![0];
    for _ in 0..IDLE + 6 {
        left.push(in_pc_on_paper(&played.second(&old, &last)).iter().filter(|&&slot| slot < 20).count());
    }
    let most = left.iter().zip(&left[1..]).map(|(a, b)| b - a).max().unwrap() as u64;
    assert_eq!((left[IDLE as usize - 1], *left.last().unwrap()), (0, 20), "{left:?}");
    assert!((1..=A_SECOND / (2 * 8 * MB)).contains(&most), "{left:?}");

    let more: Vec<_> = old.iter().copied().chain([at(40, 50, 8, false)]).collect();
    let textures = played.second(&more, &last);
    assert!(!in_pc_on_paper(&textures).contains(&40));
    assert_eq!(textures.iter().find(|t| t.slot == 40).unwrap().used(), Used::Drawn);
    assert_eq!(played.count.sums.new_most, 20 * 8 * MB, "a texture just shown is no change of what is seen");
}

#[test]
fn the_share_named_again_is_told_for_each_rest() {
    let mut played = Played::new(4);
    let standing: Vec<_> = (0..4).map(|n| at(n, n + 1, 4, false)).collect();
    played.second(&standing, &[0, 1, 2, 3]);
    played.seconds(REST[1] + SOON - 1, &standing, &[0]);
    let textures = played.second(&standing, &[0, 1]);
    let rested = |seconds: u32| textures.iter().map(|t| t.rested(seconds)).collect::<Vec<_>>();
    assert_eq!(rested(REST[0]), [None, Some(true), Some(false), Some(false)]);
    assert_eq!(rested(REST[1]), [None, Some(true), Some(false), Some(false)]);
    assert_eq!(rested(REST[2]), [None; 4]);
    played.by_rays = vec![2];
    played.unknown = vec![3];
    let textures = played.second(&standing, &[0]);
    assert_eq!(textures.iter().map(|t| t.rested(REST[0])).collect::<Vec<_>>(), [None, Some(true), None, None]);
}

fn views(count: u32) -> u64 {
    let (asked, mut heap) = ([0, count, 1, 0, 0, 0, 0, 0], std::ptr::null());
    let iid = &crate::textures::resource::PAGEABLE_IIDS[0];
    assert_eq!(descriptor::create_heap(std::ptr::null(), asked.as_ptr().cast(), iid, &mut heap), 0);
    descriptor::heap(heap).end() - u64::from(count) * RECORD
}

fn show(address: u64, at: u64) {
    let resource = [3, 0, 0, 0, 64, 0, 64, 0x10001, 28, 1, 0, 1, 0, 0];
    let (rgba, plane, as_is) = (28, 4, 0x1688);
    let mut desc = [rgba, plane, as_is, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    (desc[10], desc[11]) = (address as u32, (address >> 32) as u32);
    descriptor::create_placed_srv(std::ptr::null(), &resource, &desc, at);
}

fn in_a_process_that_counts(name: &str) -> bool {
    if is_the_child() {
        return true;
    }
    let mut test = a_process_for(module_path!(), name, true);
    let output = test.env("COROQ_TEXTURES_BY_USE", "count").output().expect("run the test in a process of its own");
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && said.contains("1 passed"), "{said}\n{}", String::from_utf8_lossy(&output.stderr));
    false
}

fn made(textures: usize, in_pc: std::ops::Range<usize>) {
    crate::host::install_warp_or_say_why();
    crate::host::host().expect("a device");
    with_mips(|m| {
        m.slots = (0..textures).map(|_| shown(64)).collect();
        for (n, slot) in m.slots.iter().enumerate() {
            let made = || texture_of(slot).texture(Maker::Thread).map(drop).expect("a texture");
            if in_pc.contains(&n) { crate::textures::heap::in_pc_for_test(made) } else { made() }
        }
    });
}

fn told<const N: usize>() -> (u32, [u32; N]) {
    (PICTURES[1].load(Relaxed), std::array::from_fn(|n| MARKS[n].times.load(Relaxed)))
}

#[test]
fn a_table_filled_in_a_counted_picture_names_its_textures() {
    if !in_a_process_that_counts("a_table_filled_in_a_counted_picture_names_its_textures") {
        return;
    }
    made(5, 0..2);
    let table = views(8);
    (0..5).for_each(|n| show(handle_of(n, 1), table + u64::from(n) * RECORD));
    show(0x12_3400_0000, table + 5 * RECORD);
    descriptor::create_cbv(std::ptr::null(), &[0x4000, 0, 256, 0], table + 6 * RECORD);
    let layout = |entries: u32| [0, 0, entries, 0, 0, 0];
    let filled = |from: u64, entries: u32| tablefill::filled(table + from * RECORD, layout(entries).as_ptr() as u64);
    frame::pass_for_test(6);
    filled(0, 8);
    assert_eq!(told(), (0, [0; 5]), "one picture in eight is counted");
    frame::pass_for_test(1);
    filled(1, 2);
    filled(2, 6);
    filled(1, 1);
    tablefill::filled(table, 0);
    assert_eq!(told(), (1, [0, 1, 1, 1, 1]), "once a picture, whatever else the tables hold");
    second();
    frame::pass_for_test(7);
    filled(0, 8);
    frame::pass_for_test(1);
    filled(2, 1);
    filled(3, 5);
    assert_eq!(told(), (2, [0, 1, 2, 2, 2]));
    second();
    second();
    let [in_pc, on_card] = with_mips(|m| [0, 2].map(|n: usize| texture_of(&m.slots[n]).bytes().expect("its bytes")));
    let count = COUNT.lock().unwrap();
    assert_eq!((count.second, count.sums.pictures), (2, 2), "a second without a counted picture does not count");
    assert_eq!(count.sums.named, [6 * on_card, in_pc], "three on the card twice, one in the PC's memory once");
    assert_eq!(count.past.iter().map(|past| past.named).collect::<Vec<_>>(), [0, 0b10, 0b11, 0b11, 0b11]);
}

#[test]
fn a_materials_list_names_its_textures_when_a_draw_binds_it() {
    if !in_a_process_that_counts("a_materials_list_names_its_textures_when_a_draw_binds_it") {
        return;
    }
    const FIRST: u32 = FIRST_SLOT + 2;
    made(9, 0..0);
    let base = views(FIRST + 16);
    let slot = |n: u32| FIRST + n;
    (0..9).for_each(|n| show(handle_of(n, 1), base + u64::from(slot(n)) * RECORD));
    show(handle_of(0, 1), base + 3 * RECORD);
    show(0x12_3400_0000, base + u64::from(slot(9)) * RECORD);
    let slots = [
        vec![slot(0), slot(1), 0x27, slot(9), slot(1)],
        vec![slot(1), slot(2)],
        vec![slot(3), u32::MAX, FIRST + 16],
        vec![slot(4)],
        vec![slot(4), slot(5)],
    ];
    let mut memory: Vec<u32> = slots.concat();
    let lists_at = lend(&memory);
    let offset = |n: usize| slots[..n].iter().map(Vec::len).sum::<usize>() * size_of::<u32>();
    let list = |n: usize| List { at: lists_at + offset(n), slots: slots[n].len(), views: base };
    let [drawn, twice, other, hit, idle] = std::array::from_fn(list);
    [drawn, twice, other, hit, idle].into_iter().for_each(list_made);
    frame::pass_for_test(6);
    list_drawn(drawn);
    assert_eq!(told(), (0, [0; 9]), "one picture in eight is counted");
    frame::pass_for_test(1);
    [drawn, twice, drawn, other].into_iter().for_each(list_drawn);
    assert_eq!(told(), (1, [1, 1, 1, 1, 0, 0, 0, 0, 0]), "a slot of another kind and one that is none name nothing");
    assert_eq!(LISTS.load(Relaxed), 3, "a list is read once a picture");

    let layers = [0.5f32.to_bits(), slot(6), slot(7), slot(8), 7, slot(5), slot(5), 1, 3, slot(5), slot(5), 2];
    let constants = lend(&layers) as u64;
    let table = views(4);
    let show_constants = |n: u64, size: u32| {
        let at = [constants as u32, (constants >> 32) as u32, size, 0];
        descriptor::create_cbv(std::ptr::null(), &at, table + n * RECORD);
    };
    show_constants(0, 2 * LAYERS_WITHIN);
    show_constants(1, size_of_val(&layers) as u32);
    let layout = [0u32, 0, 1, 0, 0, 0];
    tablefill::filled(table, layout.as_ptr() as u64);
    assert_eq!(told::<9>().1[6..], [0; 3], "too long to be a material's layers");
    tablefill::filled(table + RECORD, layout.as_ptr() as u64);
    assert_eq!(told(), (1, [1, 1, 1, 1, 0, 0, 1, 1, 1]), "three slots in a row are the textures of a layer");

    const WORDS: usize = 29;
    let mut records = vec![0u32; 3 * WORDS];
    let mut hits = |n: usize, list: usize, texture: u32| (records[n * WORDS + 16], records[n * WORDS + 13]) = (offset(list) as u32, texture);
    hits(0, 3, 0);
    hits(1, 3, 0x27);
    hits(2, 4, slot(7));
    let [first, lists] = [AtomicUsize::new(records.as_ptr() as usize), AtomicUsize::new(lists_at)];
    let count = std::sync::atomic::AtomicU16::new(2);
    hit_records_are_at(HitRecords {
        first: first.as_ptr() as usize,
        count: count.as_ptr() as usize,
        lists: lists.as_ptr() as usize,
        record: WORDS * size_of::<u32>(),
        list_at: 64,
        textures_at: [52, 60],
    });
    let told = |count: &Count| {
        let known = |n: usize| {
            let Known { any, by_rays } = count.known(n, 1);
            (u8::from(any), u8::from(by_rays))
        };
        ([count.lists.made, count.lists.hit], std::array::from_fn::<_, 9, _>(known))
    };
    second();
    let mut counted = COUNT.lock().unwrap();
    let drawn_too = [(1, 0), (1, 0), (1, 0), (1, 0), (1, 1), (1, 0), (0, 0), (0, 0), (0, 0)];
    assert_eq!(told(&counted), ([5, 1], drawn_too), "what only a layer names stands in no list");
    assert!(!counted.known(1, 2).any, "another texture took the place");
    let mut look = |records: u16| {
        count.store(records, Relaxed);
        counted.lists.look(HIT_RECORDS.get().copied());
        told(&counted)
    };
    let all_hit = [(1, 0), (1, 0), (1, 0), (1, 0), (1, 1), (1, 1), (0, 0), (0, 1), (0, 0)];
    assert_eq!(look(3), ([5, 2], all_hit));
    assert_eq!(look(1), ([5, 1], drawn_too));
    count.store(3, Relaxed);
    frame::pass_for_test(COUNTED);
    list_drawn(drawn);
    assert_eq!(look(0), ([5, 2], all_hit), "the title begins the next picture's records");
    assert_eq!(look(0).0, [5, 0], "rays hit nothing any more");
    first.store(0, Relaxed);
    assert_eq!(look(3).0, [5, 0], "no record was ever written");
    memory[offset(4) / size_of::<u32>()] = slot(8);
    let left = std::array::from_fn(|n| (u8::from(n < 5), 0));
    assert_eq!(look(3), ([4, 0], left), "the title gave that memory to something else");
    list_made(idle);
    assert_eq!(look(3).0, [5, 0], "the material has a new list");
}
