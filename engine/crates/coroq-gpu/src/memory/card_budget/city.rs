// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use super::pressure::steps;
use super::trim::{self, Candidate, Gone, Sources};
use super::{Grow, Kind, evacuate_first, evacuate_fits, level_of, rules};
use crate::memory::host_pools::{Pool, under_seven_gigabytes};
use crate::textures::heap::refused::{SIZE_POOL, SIZES, size_class};
use crate::textures::mips::{self, ReadyRoom, to_card};

const MB: u64 = 1 << 20;
const TICKS: u32 = 4;
const FULL_PCT: u64 = 92;
const VIEW: u32 = 12;
const LOOP: u32 = 48;
const COPY: u64 = 8 * MB;
const GEOMETRY: u64 = 8 * MB;
const TEXTURES: [(u64, u32); 2] = [(4 * MB, 1), (MB, 8)];

fn heap_of(texture: u64) -> u64 {
    rules::GRAIN_BLOCKS[SIZE_POOL[size_class(texture)]]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Target,
    Rays,
    Streamed,
    Kept,
    Geometry,
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Alone,
    Heap(u64),
    Pc,
}

#[derive(Clone, Debug)]
struct Piece {
    name: u64,
    what: What,
    block: u32,
    bytes: u64,
    used: u32,
    place: Place,
    cold: bool,
}

impl Piece {
    fn priority(&self) -> u32 {
        match self.what {
            What::Target => under_seven_gigabytes(Some(Pool::AliasPool), false),
            What::Rays => under_seven_gigabytes(Some(Pool::RayTracing), false),
            What::Streamed => under_seven_gigabytes(Some(Pool::Streamed), false),
            What::Kept => level_of(Kind::StreamedCold, true).priority(),
            What::Geometry => under_seven_gigabytes(Some(Pool::Geometry), false),
            What::Copy if self.cold => level_of(Kind::ColdCopy, true).priority(),
            What::Copy => under_seven_gigabytes(Some(Pool::Copies), false),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Unit {
    what: What,
    bytes: u64,
    used: u32,
    priority: u32,
}

struct Filled {
    class: usize,
    size: u64,
    shown: u64,
    kept: u64,
    newest: u32,
}

impl Filled {
    fn free(&self) -> u64 {
        self.size - self.shown - self.kept
    }
}

#[derive(Default)]
struct Pieces {
    all: Vec<Piece>,
    out: BTreeSet<u64>,
    tick: u32,
    names: u64,
}

fn moment(tick: u32) -> u64 {
    u64::from(tick * 5) << 32 | u64::from(tick * 5 / 2)
}

impl Pieces {
    fn name(&mut self) -> u64 {
        self.names += 1;
        self.names
    }

    fn add(&mut self, what: What, block: u32, bytes: u64, place: Place) {
        let name = self.name();
        self.all.push(Piece { name, what, block, bytes, used: self.tick, place, cold: false });
    }

    fn sum(&self, of: impl Fn(&Piece) -> bool) -> u64 {
        self.all.iter().filter(|p| of(p)).map(|p| p.bytes).sum()
    }

    fn units(&self) -> BTreeMap<u64, Unit> {
        let mut units = BTreeMap::new();
        for p in &self.all {
            let (name, bytes) = match p.place {
                Place::Alone => (p.name, p.bytes),
                Place::Heap(heap) => (heap, heap_of(p.bytes)),
                Place::Pc => continue,
            };
            let unit = units.entry(name).or_insert(Unit { what: p.what, bytes, used: p.used, priority: p.priority() });
            if p.priority() > unit.priority {
                (unit.what, unit.priority) = (p.what, p.priority());
            }
            unit.used = unit.used.max(p.used);
        }
        units
    }

    fn on_card(&self) -> u64 {
        self.units().iter().filter(|(name, _)| !self.out.contains(name)).map(|(_, unit)| unit.bytes).sum()
    }

    fn heaps(&self) -> BTreeMap<u64, Filled> {
        let mut heaps: BTreeMap<u64, Filled> = BTreeMap::new();
        for p in &self.all {
            let Place::Heap(heap) = p.place else { continue };
            let empty = Filled { class: size_class(p.bytes), size: heap_of(p.bytes), shown: 0, kept: 0, newest: 0 };
            let filled = heaps.entry(heap).or_insert(empty);
            if p.what == What::Kept {
                filled.kept += p.bytes;
                filled.newest = filled.newest.max(p.used);
            } else {
                filled.shown += p.bytes;
            }
        }
        heaps
    }

    fn free(&self) -> [u64; SIZES] {
        let mut free = [0; SIZES];
        self.heaps().values().for_each(|h| free[h.class] += h.free());
        free
    }

    fn hole(&self, bytes: u64, but: Option<u64>) -> Option<u64> {
        let fits = |h: &Filled| h.class == size_class(bytes) && h.free() >= bytes;
        let heaps = self.heaps().into_iter().filter(|(name, h)| Some(*name) != but && fits(h));
        heaps.min_by_key(|(_, h)| h.free()).map(|(name, _)| name)
    }

    fn drop_oldest_kept(&mut self, idle: u32, class: Option<usize>) -> u64 {
        let last = self.tick.saturating_sub(idle);
        let kept = |p: &Piece| p.what == What::Kept && p.used <= last && class.is_none_or(|class| size_class(p.bytes) == class);
        let oldest = (0..self.all.len()).filter(|&i| kept(&self.all[i])).min_by_key(|&i| self.all[i].used);
        oldest.map_or(0, |i| self.all.remove(i).bytes)
    }

    fn drop_heap(&mut self, heap: u64) {
        self.all.retain(|p| p.place != Place::Heap(heap));
        self.out.remove(&heap);
    }
}

impl Sources for Pieces {
    fn now(&self) -> u64 {
        moment(self.tick)
    }

    fn offer(&mut self, _: u64, _: u64, out: &mut Vec<Candidate>) {
        let offered = |kind, name, used, bytes| Candidate { kind, key: [name, 0], used: moment(used), bytes, held: false, back: false };
        out.extend(self.heaps().iter().filter(|(_, h)| h.shown == 0).map(|(&n, h)| offered(trim::Kind::KeptHeap, n, h.newest, h.kept)));
        let copies = self.all.iter().filter(|p| p.what == What::Copy && p.place == Place::Alone);
        out.extend(copies.map(|p| offered(trim::Kind::Buffer, p.name, p.used, p.bytes)));
    }

    fn let_go(&mut self, kind: trim::Kind, chosen: &[Candidate]) -> Gone {
        let mut gone = Gone::none();
        for c in chosen {
            gone.push(c.bytes, ());
            if kind == trim::Kind::KeptHeap {
                self.drop_heap(c.key[0]);
            } else if let Some(p) = self.all.iter_mut().find(|p| p.name == c.key[0]) {
                p.place = Place::Pc;
            }
        }
        gone
    }
}

#[derive(Clone, Copy, Debug)]
struct Moved {
    second: u32,
    name: u64,
    what: What,
    priority: u32,
    back: bool,
}

struct City {
    budget: u64,
    pieces: Pieces,
    card: steps::Card,
    trim: trim::State,
    ready: ReadyRoom,
    pressed: bool,
    waiting: [u64; SIZES],
    refused: [[u32; SIZES]; 2],
    asked: u64,
    returns: bool,
    returned: u32,
    moved: Vec<Moved>,
    most: u64,
}

impl City {
    fn new(budget: u64, returns: bool) -> City {
        let mut city = City {
            budget,
            pieces: Pieces::default(),
            card: steps::Card::new(),
            trim: trim::State::new(None),
            ready: ReadyRoom::default(),
            pressed: false,
            waiting: [0; SIZES],
            refused: [[0; SIZES]; 2],
            asked: 0,
            returns,
            returned: 0,
            moved: Vec::new(),
            most: 0,
        };
        (0..28).for_each(|_| city.pieces.add(What::Target, 0, 100 * MB, Place::Alone));
        (0..6).for_each(|_| city.pieces.add(What::Rays, 0, 50 * MB, Place::Alone));
        (0..40).for_each(|_| city.copy(LOOP, COPY));
        city
    }

    fn second(&self) -> u32 {
        self.pieces.tick / TICKS
    }

    fn room(&self, bytes: u64) -> bool {
        rules::may_grow(self.pieces.on_card(), 0, bytes, rules::target(self.budget))
    }

    fn geometry(&mut self, block: u32) {
        let fits = self.room(GEOMETRY);
        if !fits {
            self.asked = self.asked.max(GEOMETRY);
        }
        let in_pc = rules::gate_route(fits, false, true, GEOMETRY, true, true) == Grow::Pc;
        self.pieces.add(What::Geometry, block, GEOMETRY, if in_pc { Place::Pc } else { Place::Alone });
    }

    fn copy(&mut self, block: u32, bytes: u64) {
        let (budget, used) = (self.budget, self.pieces.on_card());
        let cap = rules::copy_placement_cap(budget, true, 0, None);
        let on_card = rules::may_place(used, 0, bytes, budget, rules::margin(budget), cap);
        self.pieces.add(What::Copy, block, bytes, if on_card { Place::Alone } else { Place::Pc });
    }

    fn texture(&mut self, block: u32, bytes: u64) {
        let place = if let Some(heap) = self.pieces.hole(bytes, None) {
            Place::Heap(heap)
        } else if self.room(heap_of(bytes)) {
            Place::Heap(self.pieces.name())
        } else {
            let class = size_class(bytes);
            self.refused[1][class] += 1;
            self.waiting[class] += bytes;
            self.asked = self.asked.max(heap_of(bytes));
            Place::Pc
        };
        self.pieces.add(What::Streamed, block, bytes, place);
    }

    fn shown(&mut self, blocks: Range<u32>, density: u32) {
        let tick = self.pieces.tick;
        let shown = |block: u32| block < LOOP && (block + LOOP - blocks.start % LOOP) % LOOP < VIEW;
        self.pieces.all.retain(|p| {
            shown(p.block) || !(p.what == What::Geometry || p.what == What::Streamed && p.place == Place::Pc)
        });
        for p in &mut self.pieces.all {
            match p.what {
                What::Target | What::Rays | What::Geometry => p.used = tick,
                What::Kept | What::Streamed if shown(p.block) => (p.what, p.used) = (What::Streamed, tick),
                What::Streamed => p.what = What::Kept,
                What::Copy if p.block >= LOOP || shown(p.block) => (p.used, p.cold) = (tick, false),
                _ => {}
            }
        }
        for block in blocks.map(|block| block % LOOP) {
            let count = |all: &[Piece], what, bytes| {
                all.iter().filter(|p| p.what == what && p.block == block && p.bytes == bytes).count() as u32
            };
            if count(&self.pieces.all, What::Copy, COPY) == 0 {
                self.copy(block, COPY);
            }
            (count(&self.pieces.all, What::Geometry, GEOMETRY)..density).for_each(|_| self.geometry(block));
            for (bytes, of_each) in TEXTURES {
                (count(&self.pieces.all, What::Streamed, bytes)..density * of_each).for_each(|_| self.texture(block, bytes));
            }
        }
    }

    fn system(&mut self) {
        let (second, tick) = (self.second(), self.pieces.tick);
        let mut units = self.pieces.units();
        self.pieces.out.retain(|name| units.contains_key(name));
        let mut on_card = self.pieces.on_card();
        let mut note = |name, unit: &Unit, back| {
            self.moved.push(Moved { second, name, what: unit.what, priority: unit.priority, back });
        };
        while on_card > self.budget {
            let here = units.iter().filter(|(name, _)| !self.pieces.out.contains(name));
            let Some((&name, &unit)) = here.min_by_key(|(_, unit)| (unit.priority, unit.used)) else { break };
            self.pieces.out.insert(name);
            on_card -= unit.bytes;
            units.remove(&name);
            note(name, &unit, false);
        }
        for (&name, unit) in units.iter().filter(|(_, unit)| unit.used == tick) {
            if self.pieces.out.contains(&name) && on_card + unit.bytes <= self.budget {
                self.pieces.out.remove(&name);
                on_card += unit.bytes;
                note(name, unit, true);
            }
        }
    }

    fn engine(&mut self) {
        let budget = self.budget;
        let (target, used) = (rules::target(budget), self.pieces.on_card());
        let reserve = rules::reserve(budget);
        let recent = if used <= budget { 10 * TICKS } else { 0 };
        while self.pieces.sum(|p| p.what == What::Kept) > mips::kept_most(target) && self.pieces.drop_oldest_kept(recent, None) > 0 {}
        self.pressed = rules::pressed(used, target, reserve, self.pressed);
        let asked = if self.pressed { rules::kept_asked(used, reserve, target) } else { 0 };
        while self.pieces.free().iter().sum::<u64>() < asked && self.pieces.drop_oldest_kept(recent, None) > 0 {}
        self.give_way();
        let load = trim::rules::Load { used: self.pieces.on_card(), kept: self.kept(), budget };
        trim::step(&mut self.trim, Some(load), &mut self.pieces, false, 0);
        if self.pieces.tick.is_multiple_of(TICKS) {
            self.empty_heaps(recent);
            self.evacuate();
            self.bring_back();
            self.copies_give_way();
        }
    }

    fn kept(&self) -> u64 {
        self.pieces.sum(|p| p.what == What::Kept)
    }

    fn give_way(&mut self) {
        let ms = u64::from(self.pieces.tick) * 1000 / u64::from(TICKS);
        let asked = self.ready.asked(std::mem::take(&mut self.waiting), self.pieces.free(), ms);
        for (class, mut asked) in asked.into_iter().enumerate() {
            while asked > 0 {
                let gone = self.pieces.drop_oldest_kept(2 * TICKS, Some(class));
                asked = if gone == 0 { 0 } else { asked.saturating_sub(gone) };
            }
        }
    }

    fn empty_heaps(&mut self, recent: u32) {
        let last = self.pieces.tick.saturating_sub(recent);
        let kept = self.pieces.heaps().into_iter().filter(|(_, h)| h.shown == 0 && h.newest <= last);
        let whole = kept.map(|(name, h)| (h.kept, name)).collect();
        for heap in rules::whole_heaps(whole, std::mem::take(&mut self.asked), rules::GRAIN_BLOCKS[0]) {
            self.pieces.drop_heap(heap);
        }
    }

    fn evacuate(&mut self) {
        let heaps: Vec<_> = self.pieces.heaps().into_iter().map(|(name, h)| (name, h.shown, h.size)).collect();
        let Some(heap) = evacuate_first(&heaps) else { return };
        self.pieces.all.retain(|p| p.what != What::Kept || p.place != Place::Heap(heap));
        let (mut copied, mut moves) = (0, 0);
        for i in 0..self.pieces.all.len() {
            let bytes = self.pieces.all[i].bytes;
            if self.pieces.all[i].place == Place::Heap(heap) && evacuate_fits(copied, moves, bytes) {
                let Some(hole) = self.pieces.hole(bytes, Some(heap)) else { break };
                self.pieces.all[i].place = Place::Heap(hole);
                (copied, moves) = (copied + bytes, moves + 1);
            }
        }
    }

    fn bring_back(&mut self) {
        let [before, now] = self.refused;
        self.refused[0] = now;
        if !self.returns {
            return;
        }
        let mut pass = to_card::Pass::new(self.pieces.free(), std::array::from_fn(|i| before[i] == now[i]));
        let in_pc = |p: &Piece| p.what == What::Streamed && p.place == Place::Pc;
        let mut waiting: Vec<usize> = (0..self.pieces.all.len()).filter(|&i| in_pc(&self.pieces.all[i])).collect();
        waiting.sort_by_key(|&i| std::cmp::Reverse(self.pieces.all[i].bytes));
        for i in waiting {
            let bytes = self.pieces.all[i].bytes;
            if pass.takes(bytes)
                && let Some(hole) = self.pieces.hole(bytes, None)
            {
                self.pieces.all[i].place = Place::Heap(hole);
                pass.placed(bytes);
                self.returned += 1;
            }
        }
        for (waiting, asked) in self.waiting.iter_mut().zip(pass.asks()) {
            *waiting += asked;
        }
    }

    fn copies_give_way(&mut self) {
        let (budget, tick) = (self.budget, self.pieces.tick);
        let units = self.pieces.units();
        let moved = self.pieces.out.iter().filter_map(|name| units.get(name)).map(|unit| unit.bytes).sum();
        let u = steps::Use { used: self.pieces.on_card(), kept: self.kept(), budget, moved };
        let level = self.card.second(&u, FULL_PCT, rules::margin(budget));
        let idle = |p: &Piece| p.what == What::Copy && p.place == Place::Alone && p.used + 10 * TICKS <= tick;
        if level >= steps::LOWER {
            self.pieces.all.iter_mut().filter(|p| idle(p)).for_each(|p| p.cold = true);
        }
        let mut goal = if level >= steps::GIVE { steps::give_goal(u.demand(), budget, FULL_PCT) } else { 0 };
        for p in self.pieces.all.iter_mut().filter(|p| idle(p)) {
            if goal == 0 {
                break;
            }
            goal = goal.saturating_sub(p.bytes);
            p.place = Place::Pc;
        }
    }

    fn drive(&mut self, seconds: u32, from: u32, density: u32) {
        for tick in 0..seconds * TICKS {
            self.tick(from + tick / (2 * TICKS), density);
        }
    }

    fn stand(&mut self, seconds: u32, at: u32, density: u32) {
        (0..seconds * TICKS).for_each(|_| self.tick(at, density));
    }

    fn tick(&mut self, first: u32, density: u32) {
        self.pieces.tick += 1;
        self.shown(first..first + VIEW, density);
        self.system();
        self.most = self.most.max(self.pieces.on_card());
        self.engine();
    }

    fn in_pc(&self, what: What) -> u64 {
        self.pieces.sum(|p| p.what == what && p.place == Place::Pc)
    }

    fn waits_beside_a_hole(&self) -> bool {
        let mut waiting = self.pieces.all.iter().filter(|p| p.what == What::Streamed && p.place == Place::Pc);
        waiting.any(|p| self.pieces.hole(p.bytes, None).is_some())
    }

    fn told(&self) -> String {
        let mb = |what: What, pc: bool| self.pieces.sum(|p| p.what == what && (p.place == Place::Pc) == pc) / MB;
        format!(
            "{} s, {} MB on a budget of {}: textures {} ({} in the PC) + {} kept, {} free in their heaps, geometry {} ({} in \
             the PC), copies {} ({} in the PC); {} refused, {} back; the system moved {} out, {} back",
            self.second(),
            self.pieces.on_card() / MB,
            self.budget / MB,
            mb(What::Streamed, false),
            mb(What::Streamed, true),
            mb(What::Kept, false),
            self.pieces.free().iter().sum::<u64>() / MB,
            mb(What::Geometry, false),
            mb(What::Geometry, true),
            mb(What::Copy, false),
            mb(What::Copy, true),
            self.refused[1].iter().sum::<u32>(),
            self.returned,
            self.moved.iter().filter(|m| !m.back).count(),
            self.moved.iter().filter(|m| m.back).count()
        )
    }

    fn moves(&self, seconds: Range<u32>) -> Vec<Moved> {
        self.moved.iter().copied().filter(|m| seconds.contains(&m.second)).collect()
    }
}

const ROAD: u32 = 1;
const STREETS: u32 = 5;
const BUDGETS: [(u64, u64); 2] = [(4_520, 400), (5_187, 32)];

#[test]
fn a_city_holds_on_a_card_of_6_gb_and_nothing_goes_back_and_forth() {
    for (budget, textures_in_pc) in BUDGETS {
        let mut city = City::new(budget * MB, true);
        city.drive(30, 0, ROAD);
        println!("the road: {}", city.told());
        assert_eq!(city.refused[1], [0; SIZES], "the road has all it asks for: {}", city.told());
        for from in (15..165).step_by(15) {
            city.drive(30, from, STREETS);
            println!("the city: {}", city.told());
            let settled = from >= 60;
            let told = city.told();
            assert!(!settled || city.in_pc(What::Geometry) == 0, "what every picture reads whole is on the card: {told}");
            assert!(city.in_pc(What::Streamed) <= textures_in_pc * MB, "the textures left in the PC do not pile up: {told}");
        }

        assert!(city.most <= rules::target(budget * MB), "never past the target: {}", city.told());
        assert!(city.moves(0..u32::MAX).is_empty(), "the system never has to choose: {}", city.told());
    }
}

#[test]
fn a_texture_refused_in_a_rush_comes_back_to_the_card_once_the_player_stops() {
    for (budget, gain) in [(4_520, 0), (5_187, 32)] {
        let [stays, comes_back] = [false, true].map(|returns| {
            let mut city = City::new(budget * MB, returns);
            city.drive(30, 0, ROAD);
            city.drive(12, 15, STREETS);
            println!("returns {returns}, in the rush: {}", city.told());
            city.stand(20, 21, STREETS);
            println!("returns {returns}, standing still: {}", city.told());
            city
        });
        let told = comes_back.told();
        assert!(comes_back.in_pc(What::Streamed) + gain * MB <= stays.in_pc(What::Streamed), "{told}");
        assert!(comes_back.in_pc(What::Geometry) <= stays.in_pc(What::Geometry), "nothing taken from the geometry: {told}");
        assert!(!comes_back.waits_beside_a_hole(), "none waits in the PC while its size has room on the card: {told}");
        assert!(comes_back.moved.is_empty(), "the system never has to choose: {told}");
    }
}

#[test]
fn what_another_program_takes_is_made_up_with_the_least_useful_first_and_comes_back_once() {
    for ((budget, textures_in_pc), taken, moves) in BUDGETS.into_iter().flat_map(|b| [(b, 300, false), (b, 800, true)]) {
        let mut city = City::new(budget * MB, true);
        city.drive(30, 0, ROAD);
        city.drive(90, 15, STREETS);
        let cut = city.second();
        city.budget -= taken * MB;
        city.drive(30, 60, STREETS);
        println!("30 s with {taken} MB less: {}", city.told());
        let back = city.second();
        city.budget += taken * MB;
        city.drive(120, 75, STREETS);
        println!("two minutes after: {}", city.told());

        let out: Vec<Moved> = city.moved.iter().copied().filter(|m| !m.back).collect();
        assert_eq!(!out.is_empty(), moves, "the room left takes in what a browser asks for: {}", city.told());
        assert!(out.iter().all(|m| m.second >= cut && !matches!(m.what, What::Target | What::Rays)), "{out:?}");
        for second in cut..=back {
            let priorities: Vec<u32> = out.iter().filter(|m| m.second == second).map(|m| m.priority).collect();
            assert!(priorities.is_sorted(), "the least useful first: {out:?}");
        }
        let mut times = HashMap::new();
        for m in &out {
            *times.entry(m.name).or_insert(0) += 1;
        }
        assert!(times.values().all(|&n| n == 1), "nothing leaves twice: {times:?}");
        assert!(city.moves(back + 5..u32::MAX).is_empty(), "calm again 5 s later: {}", city.told());
        assert!(city.pieces.out.is_empty(), "all of it came back or was let go: {}", city.told());
        let as_before = city.in_pc(What::Geometry) == 0 && city.in_pc(What::Streamed) <= textures_in_pc * MB;
        assert!(as_before, "the card holds what it held before: {}", city.told());
    }
}
