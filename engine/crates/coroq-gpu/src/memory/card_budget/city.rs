// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;

use super::pressure::steps;
use super::trim::{self, Candidate, Gone, Sources};
use super::{Grow, Kind, level_of, rules};
use crate::memory::host_pools::{Pool, under_seven_gigabytes};

const MB: u64 = 1 << 20;
const TICKS: u32 = 4;
const FULL_PCT: u64 = 92;
const VIEW: u32 = 12;
const LOOP: u32 = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Target,
    Rays,
    Streamed,
    Kept,
    Geometry,
    Copy,
}

#[derive(Clone, Debug)]
struct Piece {
    name: u64,
    what: What,
    block: u32,
    bytes: u64,
    used: u32,
    in_pc: bool,
    out: bool,
    cold: bool,
}

impl Piece {
    fn on_card(&self) -> bool {
        !self.in_pc && !self.out
    }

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

struct Pieces {
    all: Vec<Piece>,
    tick: u32,
    made: u64,
}

fn moment(tick: u32) -> u64 {
    u64::from(tick * 5) << 32 | u64::from(tick * 5 / 2)
}

impl Pieces {
    fn on_card(&self) -> u64 {
        self.all.iter().filter(|p| p.on_card()).map(|p| p.bytes).sum()
    }

    fn sum(&self, of: impl Fn(&Piece) -> bool) -> u64 {
        self.all.iter().filter(|p| of(p)).map(|p| p.bytes).sum()
    }

    fn add(&mut self, what: What, block: u32, bytes: u64, in_pc: bool) {
        self.made += 1;
        self.all.push(Piece {
            name: self.made,
            what,
            block,
            bytes,
            used: self.tick,
            in_pc,
            out: false,
            cold: false,
        });
    }

    fn drop_oldest_kept(&mut self, idle: u32) -> bool {
        let last = self.tick.saturating_sub(idle);
        let oldest = (0..self.all.len())
            .filter(|&i| self.all[i].what == What::Kept && self.all[i].used <= last)
            .min_by_key(|&i| self.all[i].used);
        oldest.map(|i| self.all.remove(i)).is_some()
    }
}

impl Sources for Pieces {
    fn now(&self) -> u64 {
        moment(self.tick)
    }

    fn offer(&mut self, _: u64, _: u64, out: &mut Vec<Candidate>) {
        out.extend(self.all.iter().filter(|p| p.on_card()).filter_map(|p| {
            let kind = match p.what {
                What::Kept => trim::Kind::KeptHeap,
                What::Copy => trim::Kind::Buffer,
                _ => return None,
            };
            Some(Candidate { kind, key: [p.name, 0], used: moment(p.used), bytes: p.bytes, held: false, back: false })
        }));
    }

    fn let_go(&mut self, kind: trim::Kind, chosen: &[Candidate]) -> Gone {
        let mut gone = Gone::none();
        for c in chosen {
            gone.push(c.bytes, ());
            if kind == trim::Kind::KeptHeap {
                self.all.retain(|p| p.name != c.key[0]);
            } else if let Some(p) = self.all.iter_mut().find(|p| p.name == c.key[0]) {
                p.in_pc = true;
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
    moved: Vec<Moved>,
    most: u64,
}

impl City {
    fn new(budget: u64) -> City {
        let mut city = City {
            budget,
            pieces: Pieces { all: Vec::new(), tick: 0, made: 0 },
            card: steps::Card::new(),
            trim: trim::State::new(None),
            moved: Vec::new(),
            most: 0,
        };
        for _ in 0..28 {
            city.pieces.add(What::Target, 0, 100 * MB, false);
        }
        for _ in 0..6 {
            city.pieces.add(What::Rays, 0, 50 * MB, false);
        }
        city
    }

    fn second(&self) -> u32 {
        self.pieces.tick / TICKS
    }

    fn room(&self, bytes: u64) -> bool {
        rules::may_grow(self.pieces.on_card(), 0, bytes, rules::target(self.budget))
    }

    fn geometry(&mut self, block: u32, bytes: u64) {
        let grow = rules::gate_route(self.room(rules::GATE_SMALL_HEAP), self.room(bytes), true, bytes, true, true);
        self.pieces.add(What::Geometry, block, bytes, grow == Grow::Pc);
    }

    fn copy(&mut self, block: u32, bytes: u64) {
        let (budget, used) = (self.budget, self.pieces.on_card());
        let cap = rules::copy_placement_cap(budget, true, 0, None);
        let on_card = rules::may_place(used, 0, bytes, budget, rules::margin(budget), cap);
        self.pieces.add(What::Copy, block, bytes, !on_card);
    }

    fn texture(&mut self, block: u32, bytes: u64) {
        while !self.room(bytes) && self.pieces.drop_oldest_kept(0) {}
        self.pieces.add(What::Streamed, block, bytes, false);
    }

    fn shown(&mut self, blocks: Range<u32>, density: u32) {
        let tick = self.pieces.tick;
        let shown = |block: u32| block < LOOP && (block + LOOP - blocks.start % LOOP) % LOOP < VIEW;
        self.pieces.all.retain(|p| p.what != What::Geometry || shown(p.block));
        for p in &mut self.pieces.all {
            match p.what {
                What::Target | What::Rays => p.used = tick,
                What::Kept if shown(p.block) => (p.what, p.used) = (What::Streamed, tick),
                What::Streamed if shown(p.block) => p.used = tick,
                What::Streamed => p.what = What::Kept,
                What::Geometry => p.used = tick,
                What::Copy if p.block >= LOOP || shown(p.block) => (p.used, p.cold) = (tick, false),
                _ => {}
            }
        }
        for block in blocks.map(|block| block % LOOP) {
            let has = |all: &[Piece], what| all.iter().any(|p| p.what == what && p.block == block);
            if !has(&self.pieces.all, What::Copy) {
                self.copy(block, 8 * MB);
            }
            if !has(&self.pieces.all, What::Geometry) {
                (0..density).for_each(|_| self.geometry(block, 9 * MB));
            }
            if !has(&self.pieces.all, What::Streamed) {
                (0..density * 2).for_each(|_| self.texture(block, 6 * MB));
            }
        }
    }

    fn system(&mut self) {
        let second = self.second();
        let mut note = |p: &Piece, back| {
            self.moved.push(Moved { second, name: p.name, what: p.what, priority: p.priority(), back });
        };
        let tick = self.pieces.tick;
        while self.pieces.on_card() > self.budget {
            let first = self.pieces.all.iter_mut().filter(|p| p.on_card()).min_by_key(|p| (p.priority(), p.used));
            let Some(p) = first else { break };
            p.out = true;
            note(p, false);
        }
        let mut free = self.budget - self.pieces.on_card();
        for p in self.pieces.all.iter_mut().filter(|p| p.out && p.used == tick) {
            if p.bytes <= free {
                free -= p.bytes;
                p.out = false;
                note(p, true);
            }
        }
    }

    fn engine(&mut self) {
        let budget = self.budget;
        let most = crate::textures::mips::kept_most(rules::target(budget));
        while self.pieces.sum(|p| p.what == What::Kept) > most
            && self.pieces.drop_oldest_kept(if self.pieces.on_card() < budget { 10 * TICKS } else { 0 })
        {}
        let used = self.pieces.on_card();
        let kept = self.pieces.sum(|p| p.what == What::Kept && p.on_card());
        let load = trim::rules::Load { used, kept, budget };
        trim::step(&mut self.trim, Some(load), &mut self.pieces, false, 0);
        if !self.pieces.tick.is_multiple_of(TICKS) {
            return;
        }
        let (used, tick) = (self.pieces.on_card(), self.pieces.tick);
        let kept = self.pieces.sum(|p| p.what == What::Kept && p.on_card());
        let moved = self.pieces.sum(|p| p.out);
        let u = steps::Use { used, kept, budget, moved };
        let level = self.card.second(&u, FULL_PCT, rules::margin(budget));
        let idle = |p: &Piece| p.what == What::Copy && p.on_card() && p.used + 10 * TICKS <= tick;
        if level >= steps::LOWER {
            self.pieces.all.iter_mut().filter(|p| idle(p)).for_each(|p| p.cold = true);
        }
        let mut goal = if level >= steps::GIVE { steps::give_goal(u.demand(), budget, FULL_PCT) } else { 0 };
        for p in self.pieces.all.iter_mut().filter(|p| idle(p)) {
            if goal == 0 {
                break;
            }
            goal = goal.saturating_sub(p.bytes);
            p.in_pc = true;
        }
    }

    fn drive(&mut self, seconds: u32, from: u32, density: u32) {
        for tick in 0..seconds * TICKS {
            self.pieces.tick += 1;
            let first = from + tick / (2 * TICKS);
            self.shown(first..first + VIEW, density);
            self.system();
            self.most = self.most.max(self.pieces.on_card());
            self.engine();
        }
    }

    fn told(&self) -> String {
        let mb = |what: What, in_pc: bool| self.pieces.sum(|p| p.what == what && p.in_pc == in_pc) / MB;
        format!(
            "{} s, {} MB on a budget of {}: textures {} + {} kept, geometry {} ({} in the PC), copies {} ({} in the PC); \
             {} moved out, {} back",
            self.second(),
            self.pieces.on_card() / MB,
            self.budget / MB,
            mb(What::Streamed, false),
            mb(What::Kept, false),
            mb(What::Geometry, false),
            mb(What::Geometry, true),
            mb(What::Copy, false),
            mb(What::Copy, true),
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

#[test]
fn a_city_holds_on_a_card_of_6_gb_and_nothing_goes_back_and_forth() {
    for budget in [4_520, 5_187] {
        let mut city = City::new(budget * MB);
        for _ in 0..40 {
            city.copy(LOOP, 8 * MB);
        }
        city.drive(30, 0, ROAD);
        println!("the road: {}", city.told());
        city.drive(60, 15, STREETS);
        println!("a minute of city: {}", city.told());
        city.drive(240, 45, STREETS);
        println!("four more: {}", city.told());

        assert!(city.most <= budget * MB, "never past the budget: {}", city.told());
        assert!(city.moves(0..u32::MAX).is_empty(), "the system never has to choose: {}", city.told());
        let shown = city.pieces.sum(|p| p.what == What::Streamed && p.on_card());
        assert!(shown > 500 * MB, "the textures of the street are on the card: {}", city.told());
        assert!(city.pieces.sum(|p| p.what == What::Geometry && p.in_pc) > 0, "what the PC can hold is there");
    }
}

#[test]
fn what_another_program_takes_is_made_up_with_the_least_useful_first_and_comes_back_once() {
    for (budget, taken, moves) in [(4_520, 300, false), (5_187, 300, false), (4_520, 800, true), (5_187, 800, true)] {
        let mut city = City::new(budget * MB);
        for _ in 0..40 {
            city.copy(LOOP, 8 * MB);
        }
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
        let mut times = std::collections::HashMap::new();
        for m in &out {
            *times.entry(m.name).or_insert(0) += 1;
        }
        assert!(times.values().all(|&n| n == 1), "nothing leaves twice: {times:?}");
        assert!(city.moves(back + 5..u32::MAX).is_empty(), "calm again 5 s later: {}", city.told());
        assert!(city.pieces.all.iter().all(|p| !p.out), "all of it came back or was let go: {}", city.told());
    }
}
