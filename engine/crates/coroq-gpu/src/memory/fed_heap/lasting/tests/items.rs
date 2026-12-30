// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::RwLock;

use super::super::in_card::Items;
use super::super::taken_items::{Asked, Found, IN_TURN, KEPT, Laid, TIMES, Taken, asked_in};
use super::*;

const PAGES: usize = 220;
const LAYOUT: [(usize, usize, usize); 4] = [(128, 8, 3000), (29_000, 912, 300), (302_612, 1580, 120), (532_212, 28, 600)];
const LAST: u32 = 0x1_FFFF;

type Item = (usize, usize);
type Late = Vec<(Item, std::ops::Range<usize>)>;

struct Game {
    title: Title,
    items: Vec<Items>,
    used: Vec<Vec<AtomicU8>>,
    free: Vec<Vec<usize>>,
    held: Vec<Item>,
    laid: Laid,
    taken: &'static Taken,
    seed: Seed,
}

impl Game {
    fn new(taken: &'static Taken, seed: u32) -> Game {
        let title = Title::new(PAGES);
        let items = LAYOUT.map(|(at, size, count)| Items { at: title.range.0 + at, size, count }).to_vec();
        let used: Vec<Vec<AtomicU8>> = items.iter().map(|items| (0..items.count).map(|_| AtomicU8::new(0)).collect()).collect();
        let flags: Vec<usize> = used.iter().map(|used| used.as_ptr() as usize).collect();
        let laid = Laid::new(title.range, &items, &flags).expect("laid out");
        let free = items.iter().map(|items| (0..items.count).rev().collect()).collect();
        Game { title, items, used, free, held: Vec::new(), laid, taken, seed: Seed(seed) }
    }

    fn at(&self, (pool, nth): Item) -> (usize, usize) {
        let Items { at, size, .. } = self.items[pool];
        (at - self.title.range.0 + nth * size, size)
    }

    fn beside(&self) -> Vec<(usize, usize)> {
        let mut at = 0;
        let mut zones = Vec::new();
        for &(from, size, count) in &LAYOUT {
            zones.push((at, from));
            at = from + size * count;
        }
        zones.push((at, PAGES * PAGE));
        zones
    }

    fn take(&mut self) -> Option<Item> {
        let pool = self.seed.next(self.items.len());
        let item = (pool, self.free[pool].pop()?);
        assert_eq!(self.used[pool][item.1].fetch_or(1, SeqCst) & 1, 0, "taken twice");
        self.taken.take(self.title.range.0 + self.at(item).0);
        self.held.push(item);
        Some(item)
    }

    fn write(&mut self, item: Item, halves: std::ops::Range<usize>) {
        let (at, size) = self.at(item);
        let half = size / 8 * 4;
        let [from, to] = [halves.start, halves.end].map(|n| [0, half, size][n]);
        let bytes: Vec<u8> = (from..to).map(|_| self.seed.next(256) as u8).collect();
        self.title.write(at + from, &bytes);
    }

    fn give_back(&mut self, nth: usize) {
        let item = self.held.swap_remove(nth);
        self.used[item.0][item.1].fetch_and(!1, SeqCst);
        let next = self.free[item.0].last().map_or(LAST, |&next| next as u32);
        self.title.write(self.at(item).0, &next.to_le_bytes());
        self.free[item.0].push(item.1);
    }

    fn write_beside(&mut self) {
        let zones = self.beside();
        let (from, to) = zones[self.seed.next(zones.len())];
        let len = (4 * (1 + self.seed.next(70))).min(to - from);
        let at = from + 4 * self.seed.next((to - from - len) / 4 + 1);
        self.title.write(at, &vec![self.seed.next(256) as u8; len]);
    }

    fn plays_an_image(&mut self, image: usize, late: &mut Late, sent_apart: impl Fn(&Title, usize, usize)) {
        for (item, halves) in std::mem::take(late) {
            self.write(item, halves);
        }
        for _ in 0..self.seed.next(40) {
            let Some(item) = self.take() else { continue };
            match self.seed.next(6) {
                0 => late.push((item, 0..2)),
                1 => {
                    self.write(item, 0..1);
                    late.push((item, 1..2));
                }
                _ => self.write(item, 0..2),
            }
        }
        for _ in 0..self.seed.next(36).min(self.held.len()) {
            let nth = self.seed.next(self.held.len());
            if late.iter().all(|&(item, _)| item != self.held[nth]) {
                self.give_back(nth);
            }
        }
        (0..self.seed.next(4)).for_each(|_| self.write_beside());
        if image % 5 == 3
            && let Some(&item) = self.held.first()
        {
            let (at, size) = self.at(item);
            let before = self.title.bytes()[at..at + size].to_vec();
            self.write(item, 0..2);
            sent_apart(&self.title, at, size);
            self.title.write(at, &before);
        }
    }

    fn announced(&self, known: &mut Known, doubts: &Doubts, how: Asked) -> Option<Found> {
        let title = &self.title;
        let whole = known.begin(doubts, title.range, title.buffer.get());
        let found = known.by_items(doubts, (!whole).then_some(&self.laid), self.taken, how);
        if found.is_none() {
            known.compare(doubts, whole);
        }
        known.send(|from, to, held| {
            held.take(from, unsafe { title.card.borrow_mut().as_mut_ptr().add(from - title.range.0) }, to - from);
        });
        found
    }

    fn the_card_is_right(&self, but: &[Item], what: &str) {
        let (card, now) = (self.title.card.borrow(), self.title.bytes());
        for &item in self.held.iter().filter(|item| !but.contains(item)) {
            let (at, size) = self.at(item);
            assert!(card[at..at + size] == now[at..at + size], "{what}: item {item:?} at {at:#x}");
        }
        for (from, to) in self.beside() {
            assert!(card[from..to] == now[from..to], "{what}: beside the pools, {from:#x}..{to:#x}");
        }
    }
}

#[test]
fn it_is_off_unless_its_switch_says_otherwise() {
    assert!([None, Some(""), Some("0"), Some("off"), Some("3")].into_iter().all(|value| asked_in(value) == Asked::No));
    assert!(["1", " on ", "TRUE", "yes"].into_iter().all(|value| asked_in(Some(value)) == Asked::Taken));
    assert_eq!(asked_in(Some("2")), Asked::Checked);
}

#[test]
fn an_item_is_found_from_any_of_its_bytes_and_what_lies_beside_the_pools_is_known() {
    static TAKEN: Taken = Taken::new();
    let game = Game::new(&TAKEN, 1);
    let start = game.title.range.0;
    let mut owner = vec![None; PAGES * PAGE];
    for (pool, &(at, size, count)) in LAYOUT.iter().enumerate() {
        (0..size * count).for_each(|k| owner[at + k] = Some((pool, k / size)));
    }
    for at in (0..PAGES * PAGE).step_by(4) {
        let expected = owner[at].map(|item| (item.0, (start + game.at(item).0, start + game.at(item).0 + game.at(item).1)));
        assert_eq!(game.laid.item(start + at), expected, "{at:#x}");
    }
    let beside = owner.chunks(PAGE).filter(|page| page.iter().any(Option::is_none)).count();
    assert_eq!(game.laid.pages_beside() as usize, beside);
    assert!(beside < PAGES / 2);
}

#[test]
fn a_layout_that_does_not_hold_is_refused() {
    let range = (0x10_0000, 0x20_0000);
    let items = |at: usize, size: usize, count: usize| Items { at, size, count };
    let good = [items(0x10_0080, 8, 100), items(0x11_0000, 912, 50)];
    assert!(Laid::new(range, &good, &[1, 1]).is_some());
    let unused = [good[0], good[1], items(0x9000, 0, 10)];
    assert_eq!(Laid::new(range, &unused, &[1, 1, 0]), Laid::new(range, &good, &[1, 1]), "a pool without items is left out");
    assert!(Laid::new(range, &[], &[]).is_none());
    for (bad, used) in [
        ([good[0], items(0x10_0100, 8, 9)], [1, 1]),
        ([good[0], items(0x0F_FFF8, 8, 1)], [1, 1]),
        ([good[0], items(0x1F_FFFC, 8, 1)], [1, 1]),
        ([good[0], items(0x11_0002, 8, 9)], [1, 1]),
        ([good[0], items(0x11_0000, 10, 9)], [1, 1]),
        ([good[0], good[1]], [1, 0]),
    ] {
        assert!(Laid::new(range, &bad, &used).is_none(), "{bad:?}");
    }
}

fn played(taken: &'static Taken, how: impl Fn(usize) -> Asked, seed: u32) -> (usize, [u64; TIMES], u64) {
    let mut game = Game::new(taken, seed);
    let (mut known, doubts) = (Known::new(), Doubts::new());
    let mut late = Late::new();
    let (mut found, mut changed, mut sent) = (0, [0; TIMES], 0);
    for image in 0..400 {
        game.plays_an_image(image, &mut late, |title, at, len| title.sent_apart(&doubts, at, len));
        let how = how(image);
        let told = game.announced(&mut known, &doubts, how);
        assert_eq!(told.is_some(), image >= TIMES && how != Asked::No, "image {image}");
        let but: Vec<Item> = late.iter().map(|&(item, _)| item).collect();
        game.the_card_is_right(&but, &format!("image {image}"));
        assert!(how == Asked::Taken || game.title.alike(), "image {image}");
        sent += known.pieces.iter().map(|&(from, to)| (to - from) as u64).sum::<u64>();
        if let Some(told) = told {
            assert_eq!((told.met.outside, told.met.first), (0, None), "image {image}");
            found += 1;
            changed.iter_mut().zip(told.changed).for_each(|(sum, n)| *sum += n);
        }
    }
    (found, changed, sent / 400)
}

#[test]
fn the_card_holds_every_item_in_use_though_only_those_just_taken_are_compared() {
    static TAKEN: [Taken; 3] = [const { Taken::new() }; 3];
    let whole = (PAGES * PAGE) as u64;
    for (n, taken) in TAKEN.iter().enumerate() {
        let (found, changed, sent) = played(taken, |_| Asked::Taken, 77 + n as u32);
        assert_eq!(found, 400 - TIMES);
        assert!(changed[0] > 0 && changed[1] > 0 && changed[2..] == [0, 0], "{changed:?}");
        assert!(sent < whole / 3, "{sent} bytes each time");
    }
}

#[test]
fn the_check_finds_nothing_elsewhere_while_the_title_keeps_to_its_rule() {
    static TAKEN: Taken = Taken::new();
    let (found, changed, _) = played(&TAKEN, |_| Asked::Checked, 5);
    assert_eq!(found, 400 - TIMES);
    assert!(changed[0] > 0 && changed[1] > 0 && changed[2..] == [0, 0], "{changed:?}");
}

#[test]
fn both_ways_take_turns() {
    static TAKEN: [Taken; 2] = [const { Taken::new() }; 2];
    for (taken, length) in TAKEN.iter().zip([1, 7]) {
        let (found, ..) = played(taken, |image| if image / length % 2 == 0 { Asked::Taken } else { Asked::No }, 9);
        assert!((190..=205).contains(&found), "{found}");
    }
}

struct Way {
    how: Asked,
    known: Known,
    doubts: Doubts,
    card: RefCell<Vec<u8>>,
}

impl Way {
    fn new(how: Asked) -> Way {
        Way { how, known: Known::new(), doubts: Doubts::new(), card: RefCell::new(vec![0; PAGES * PAGE]) }
    }

    fn sent_apart(&self, title: &Title, at: usize, len: usize) {
        title.card.swap(&self.card);
        title.sent_apart(&self.doubts, at, len);
        title.card.swap(&self.card);
    }

    fn announced(&mut self, game: &Game) -> u64 {
        game.title.card.swap(&self.card);
        game.announced(&mut self.known, &self.doubts, self.how);
        game.title.card.swap(&self.card);
        let (start, now, card) = (game.title.range.0, game.title.bytes(), self.card.borrow());
        for (from, to) in self.known.pieces.iter().map(|&(from, to)| (from - start, to - start)) {
            assert!(card[from..to] == now[from..to], "{:?}: {from:#x}..{to:#x} goes up as the title wrote it", self.how);
        }
        self.known.pieces.iter().map(|&(from, to)| (to - from) as u64).sum()
    }
}

#[test]
fn both_ways_give_the_card_the_same_bytes_but_for_the_links_of_free_items() {
    static TAKEN: [Taken; 3] = [const { Taken::new() }; 3];
    for (seed, taken) in (41..).zip(&TAKEN) {
        let mut game = Game::new(taken, seed);
        let mut ways = [Asked::No, Asked::Taken].map(Way::new);
        let (mut late, mut links, mut sent) = (Late::new(), 0, [0; 2]);
        for image in 0..400 {
            game.plays_an_image(image, &mut late, |title, at, len| ways.iter().for_each(|way| way.sent_apart(title, at, len)));
            for (way, sent) in ways.iter_mut().zip(&mut sent) {
                *sent += way.announced(&game);
            }
            let [all, some] = ways.each_ref().map(|way| way.card.borrow());
            assert!(all.as_slice() == game.title.bytes(), "image {image}: all of it compared, the card holds all of it");
            for at in (0..PAGES * PAGE).step_by(4).filter(|&at| all[at..at + 4] != some[at..at + 4]) {
                let start = game.title.range.0;
                let (pool, (item, _)) = game.laid.item(start + at).unwrap_or_else(|| panic!("image {image}: {at:#x} is beside"));
                let nth = (item - game.items[pool].at) / game.items[pool].size;
                let free = game.used[pool][nth].load(SeqCst) & 1 == 0;
                assert!(free && item == start + at, "image {image}: {at:#x} is no link of a free item, pool {pool}, item {nth}");
                links += 1;
            }
        }
        for _ in 0..PAGES.div_ceil(IN_TURN) {
            ways.iter_mut().for_each(|way| _ = way.announced(&game));
        }
        assert!(ways.iter().all(|way| way.card.borrow().as_slice() == game.title.bytes()), "once every page came in turn");
        assert!(links > 0 && sent[1] <= sent[0], "{links} links went up later, {sent:?} bytes");
    }
}

#[test]
fn an_item_the_title_did_not_take_is_looked_at_only_when_its_page_comes_in_turn() {
    static TAKEN: Taken = Taken::new();
    let mut game = Game::new(&TAKEN, 7);
    let mut ways = [Asked::No, Asked::Taken].map(Way::new);
    for _ in 0..300 {
        if let Some(item) = game.take() {
            game.write(item, 0..2);
        }
    }
    (0..12).for_each(|_| ways.iter_mut().for_each(|way| _ = way.announced(&game)));
    let (turned, beside) = (ways[1].known.turned, game.beside());
    let pages = |(from, to): (usize, usize)| from / PAGE..to.div_ceil(PAGE);
    let later = |page: usize| (page + PAGES - turned) % PAGES >= IN_TURN;
    let alone = |page: usize| beside.iter().filter(|zone| zone.0 < zone.1).all(|&zone| !pages(zone).contains(&page));
    let there = |item: Item| game.at(item).0 / PAGE..(game.at(item).0 + game.at(item).1).div_ceil(PAGE);
    let item = *game.held.iter().find(|&&item| there(item).all(|page| later(page) && alone(page))).expect("one of them");
    let (at, len) = game.at(item);
    game.write(item, 0..2);
    ways.iter_mut().for_each(|way| _ = way.announced(&game));
    let holds = |way: &Way| way.card.borrow()[at..at + len] == game.title.bytes()[at..at + len];
    assert_eq!(ways.each_ref().map(holds), [true, false], "all of it is compared one way, not the other");
    game.taken.take(game.title.range.0 + at);
    ways.iter_mut().for_each(|way| _ = way.announced(&game));
    assert_eq!(ways.each_ref().map(holds), [true, true], "taken, it is compared at once");
}

#[test]
fn what_changes_elsewhere_is_told_and_goes_up() {
    static TAKEN: [Taken; 2] = [const { Taken::new() }; 2];
    for (how, taken) in [Asked::Checked, Asked::Taken].into_iter().zip(&TAKEN) {
        let mut game = Game::new(taken, 3);
        let (mut known, doubts) = (Known::new(), Doubts::new());
        for _ in 0..200 {
            if let Some(item) = game.take() {
                game.write(item, 0..2);
            }
        }
        (0..12).for_each(|_| _ = game.announced(&mut known, &doubts, how));
        let start = game.title.range.0;
        let wide = *game.held.iter().find(|item| item.0 == 1).expect("one of them");
        let narrow = *game.held.iter().find(|item| item.0 == 0).expect("one of them");
        let unused = (1, game.free[1][0]);
        for (item, word, in_use, links) in [
            (wide, 100, true, 0),
            (wide, 0, true, 0),
            (narrow, 1, true, 0),
            (narrow, 0, true, 0),
            (unused, 7, false, 0),
            (unused, 0, false, 1),
        ] {
            let at = game.at(item).0 + 4 * word;
            let was = u32::from_le_bytes(game.title.bytes()[at..at + 4].try_into().expect("four bytes"));
            game.title.write(at, &(!was).to_le_bytes());
            let most = if how == Asked::Checked { 1 } else { PAGES.div_ceil(IN_TURN) };
            let met = (0..most).find_map(|_| {
                let met = game.announced(&mut known, &doubts, how).expect("compared").met;
                (met.outside + met.links > 0).then_some(met)
            });
            let met = met.unwrap_or_else(|| panic!("{how:?}: {item:?}, word {word}, not seen"));
            assert_eq!(
                (met.links, met.outside, met.beside, met.items),
                (links, 4 * (1 - links), 0, [0; TIMES]),
                "{item:?} {word}"
            );
            let first = met.first.map(|first| (first.at, first.pool, first.item, first.in_use));
            assert_eq!(first, (links == 0).then_some((start + at, item.0, start + game.at(item).0, in_use)));
            assert!(game.title.alike(), "{how:?}: {item:?}, word {word}");
        }
    }
}

#[test]
fn when_too_many_are_taken_all_of_it_is_compared() {
    static TAKEN: Taken = Taken::new();
    let mut game = Game::new(&TAKEN, 11);
    let (mut known, doubts) = (Known::new(), Doubts::new());
    (0..6).for_each(|_| _ = game.announced(&mut known, &doubts, Asked::Taken));
    let first = game.take().expect("one of them");
    game.write(first, 0..2);
    let there = game.title.range.0 + game.at(first).0;
    (0..KEPT).for_each(|_| TAKEN.take(there + game.at(first).1));
    for time in 0..=TIMES {
        let found = game.announced(&mut known, &doubts, Asked::Taken);
        assert_eq!(found.is_some(), time == TIMES, "time {time}");
        game.the_card_is_right(&[], &format!("time {time}"));
    }
}

#[test]
fn another_cut_or_another_card_goes_up_whole() {
    static TAKEN: Taken = Taken::new();
    let mut game = Game::new(&TAKEN, 21);
    let (mut known, doubts) = (Known::new(), Doubts::new());
    for turn in 0..4 {
        for time in 0..TIMES + 3 {
            if let Some(item) = game.take() {
                game.write(item, 0..2);
            }
            assert_eq!(game.announced(&mut known, &doubts, Asked::Taken).is_some(), time >= TIMES, "turn {turn}, time {time}");
            game.the_card_is_right(&[], &format!("turn {turn}, time {time}"));
        }
        game.title.card.borrow_mut().fill(0);
        if turn % 2 == 0 {
            game.title.buffer.set((7 + turn, 0));
        } else {
            known.range = (0, 0);
        }
    }
}

#[test]
fn whatever_many_threads_take_and_write_the_card_ends_right() {
    static TAKEN: [Taken; 2] = [const { Taken::new() }; 2];
    const THREADS: usize = 3;
    for (how, taken) in [Asked::Taken, Asked::Checked].into_iter().zip(&TAKEN) {
        let game = Game::new(taken, 1);
        let (mut known, doubts) = (Known::new(), Doubts::new());
        let (items, used, start) = (&game.items, &game.used, game.title.range.0);
        for round in 0..40u32 {
            let (stop, gate) = (AtomicBool::new(false), RwLock::new(()));
            std::thread::scope(|threads| {
                for k in 0..THREADS {
                    let (stop, gate) = (&stop, &gate);
                    threads.spawn(move || {
                        let mut seed = Seed(round * 7 + k as u32);
                        while !stop.load(Relaxed) {
                            let pool = seed.next(items.len());
                            let Items { at, size, count } = items[pool];
                            let nth = seed.next(count / THREADS / 8) * THREADS + k;
                            let word = |n: usize| unsafe { &*((at + nth * size + 4 * n) as *const std::sync::atomic::AtomicU32) };
                            let _written_before_the_next_announcement = gate.read().expect("no thread failed");
                            if used[pool][nth].load(SeqCst) & 1 == 0 {
                                used[pool][nth].fetch_or(1, SeqCst);
                                taken.take(at + nth * size);
                                (0..size / 4).for_each(|n| word(n).store(seed.0 ^ n as u32, Relaxed));
                            } else {
                                used[pool][nth].fetch_and(!1, SeqCst);
                                word(0).store(seed.0 & LAST, Relaxed);
                            }
                        }
                    });
                }
                for _ in 0..30 {
                    let found = game.announced(&mut known, &doubts, how);
                    let met = found.map(|found| (found.met.outside, found.met.first));
                    assert!(met.is_none_or(|met| met == (0, None)), "{how:?}, round {round}: {met:?}");
                    drop(gate.write().expect("no thread failed"));
                }
                stop.store(true, Relaxed);
            });
            game.announced(&mut known, &doubts, how);
            let (card, now) = (game.title.card.borrow(), game.title.bytes());
            for (pool, used) in used.iter().enumerate() {
                for nth in (0..used.len()).filter(|&nth| used[nth].load(SeqCst) & 1 != 0) {
                    let (at, size) = game.at((pool, nth));
                    assert!(card[at..at + size] == now[at..at + size], "{how:?}, round {round}: {:#x}", start + at);
                }
            }
        }
    }
}

#[test]
#[ignore = "a measure, to be run by itself"]
fn how_long_each_way_takes() {
    static TAKEN: Taken = Taken::new();
    const POOLS: [(usize, usize, usize); 14] = [
        (8, 34_800, 26_000),
        (96, 1_400, 100),
        (8, 2_700, 1_150_000),
        (64, 5_000, 32),
        (20, 500, 20),
        (32, 40_000, 200),
        (256, 600, 300_000),
        (8, 13_000, 8),
        (24, 1_200, 400),
        (912, 3_000, 240),
        (416, 2_400, 1_345_000),
        (76, 8_000, 360),
        (1580, 2_000, 1_200),
        (12, 3_000, 68),
    ];
    let len = 128 + POOLS.iter().map(|&(size, count, beside)| size * count + beside).sum::<usize>();
    let title = Title::between(128, len.next_multiple_of(PAGE));
    let mut at = title.range.0;
    let items: Vec<Items> = POOLS
        .iter()
        .map(|&(size, count, beside)| {
            let items = Items { at, size, count };
            at += size * count + beside;
            items
        })
        .collect();
    let used: Vec<Vec<u8>> = items.iter().map(|items| vec![1; items.count]).collect();
    let flags: Vec<usize> = used.iter().map(|used| used.as_ptr() as usize).collect();
    let laid = Laid::new(title.range, &items, &flags).expect("laid out");
    let (mut known, doubts, mut seed) = (Known::new(), Doubts::new(), Seed(3));
    let mut took = [(0u32, 0.0f64); 2];
    for image in 0..1200 {
        for _ in 0..150 {
            let Items { at, size, count } = items[seed.next(items.len())];
            let item = at + size * seed.next(count);
            TAKEN.take(item);
            title.write(item - title.range.0, &vec![seed.next(256) as u8; size]);
        }
        let whole = known.begin(&doubts, title.range, (1, 0));
        let new = image / 8 % 2;
        let began = Instant::now();
        let how = if new == 1 { Asked::Taken } else { Asked::No };
        if known.by_items(&doubts, (!whole).then_some(&laid), &TAKEN, how).is_none() {
            known.compare(&doubts, whole);
        }
        if !whole {
            took[new] = (took[new].0 + 1, took[new].1 + began.elapsed().as_secs_f64() * 1e3);
        }
        known.send(|from, to, held| {
            held.take(from, unsafe { title.card.borrow_mut().as_mut_ptr().add(from - title.range.0) }, to - from);
        });
    }
    let [all, some] = took.map(|(times, ms)| ms / f64::from(times));
    println!("{} pages beside the pools; all of it compared {all:.3} ms, only the items taken {some:.3} ms", laid.pages_beside());
    assert!(some < all);
}
